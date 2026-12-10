// Validates a commit subject: `type(scope): imperative summary`, scope optional.
//   node scripts/check-commit-msg.mjs <message-file>   (.githooks/commit-msg)
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const TYPES = [
  'feat',
  'fix',
  'docs',
  'chore',
  'ci',
  'perf',
  'refactor',
  'build',
  'test',
  'style',
  'revert',
];
const SUBJECT = new RegExp(`^(${TYPES.join('|')})(\\([a-z0-9][a-z0-9/._-]*\\))?!?: \\S`);
const PASS_THROUGH = /^(Merge |Revert "|fixup! |squash! |amend! )/;

export function subjectProblem(message) {
  const subject = message.split('\n').find((line) => line.trim() && !line.startsWith('#')) ?? '';
  if (PASS_THROUGH.test(subject) || SUBJECT.test(subject)) return null;
  return `Commit subject must be \`type(scope): imperative summary\` with type one of ${TYPES.join('|')} and scope a surface or platform (e.g. \`fix(sync): …\`). A nontrivial fix's body names the exact failure, the root cause, and a \`Verified:\` line listing the commands run. Got: ${JSON.stringify(subject)}`;
}

const NEEDS_VERIFIED = /^(fix|feat|perf|refactor)\b/;
const VERIFIED_THRESHOLD = 20;
const NOT_CODE = /(\.md|\.json|\.jsonl|\.lock|\.ya?ml|\.png|\.svg)$/;

const numstatRow = (line) => {
  const [added, removed, ...file] = line.split('\t');
  return [added, removed, file.join('\t')];
};

/** Changed code lines in a `git diff --numstat` listing, ignoring docs, data and lockfiles. */
export function codeLinesChanged(numstat) {
  return numstat
    .split('\n')
    .map(numstatRow)
    .filter(([added, , file]) => file && !NOT_CODE.test(file) && added !== '-')
    .reduce((sum, [added, removed]) => sum + Number(added) + Number(removed), 0);
}

/** A nontrivial code commit says how it was verified, on a `Verified:` line. */
export function verifiedProblem(message, codeLines) {
  const subject = message.split('\n').find((line) => line.trim() && !line.startsWith('#')) ?? '';
  if (!NEEDS_VERIFIED.test(subject) || codeLines <= VERIFIED_THRESHOLD) return null;
  if (/^Verified:\s*\S/m.test(message)) return null;
  return `This ${subject.split(/[(:]/)[0]} commit changes ${codeLines} lines of code: its body must name the exact failure (pipeline number, error string), the root cause, and end with a \`Verified:\` line listing the commands you ran and their results.`;
}

const PRODUCT_CODE =
  /^(src|crates\/[^/]+\/src|apps\/[^/]+\/(src|app\/src\/main|Sources|src-tauri\/src)|packages\/[^/]+\/src)\//;
const TEST_FILE = /(\.test\.|_test\.|\/tests?\/|Tests?\/)/;

/** Product-code lines a `git diff --numstat` changes, and whether it touches docs/spec. */
export function specFacts(numstat) {
  let productLines = 0;
  let specTouched = false;
  for (const [added, removed, file] of numstat.split('\n').map(numstatRow)) {
    if (!file || added === '-') continue;
    if (file.startsWith('docs/spec/')) specTouched = true;
    else if (PRODUCT_CODE.test(file) && !TEST_FILE.test(file))
      productLines += Number(added) + Number(removed);
  }
  return { productLines, specTouched };
}

/** A fix/feat that changes product behavior updates docs/spec, or says on a `Spec:` line why not. */
export function specProblem(message, { productLines, specTouched }) {
  const subject = message.split('\n').find((line) => line.trim() && !line.startsWith('#')) ?? '';
  if (!/^(fix|feat)\b/.test(subject) || productLines === 0 || specTouched) return null;
  if (/^Spec:\s*\S/m.test(message)) return null;
  return `This ${subject.split(/[(:]/)[0]} commit changes ${productLines} lines of product code but no docs/spec/ file. Record the behavior in its docs/spec/<area>.md line, or add a \`Spec:\` line saying why the spec already covers it (for example \`Spec: unchanged — restores sync.md's push-first line\`).`;
}

const TAKES_VALUE = new Set([
  '-m',
  '-F',
  '-c',
  '-C',
  '-t',
  '--message',
  '--file',
  '--reuse-message',
  '--reedit-message',
  '--template',
  '--author',
  '--date',
  '--fixup',
  '--squash',
  '--trailer',
  '--cleanup',
]);

/**
 * True when the `git commit` that ran this hook rewrites HEAD (`--amend`, also a rebase
 * reword). Takes the exact argv when it is known, so a message that mentions --amend is
 * not mistaken for the flag; a flattened `ps` string is matched word by word.
 */
export function isAmend(commitArgs) {
  const argv = Array.isArray(commitArgs) ? commitArgs : commitArgs.split(/\s+/);
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--') return false;
    if (/^--am(e(nd?)?)?$/.test(arg)) return true;
    if (TAKES_VALUE.has(arg) || /^-[a-zA-Z]*[mFcCt]$/.test(arg)) i++;
  }
  return false;
}

/** The argv of the `git commit` process that ran this hook: /proc when present, else ps. */
function parentArgv() {
  try {
    return fs.readFileSync(`/proc/${process.ppid}/cmdline`, 'utf8').split('\0').filter(Boolean);
  } catch {
    return execFileSync('ps', ['-o', 'args=', '-p', String(process.ppid)], { encoding: 'utf8' });
  }
}

const EMPTY_TREE = '4b825dc642cb6eb9a060e54bf8d69288fbee4904';

/**
 * The commit's whole change as numstat lines. An amend replaces HEAD, so it is measured
 * against HEAD's parent, not HEAD. Renames are split into delete + add so a docs file
 * moved into src/ counts as product code; -z keeps non-ASCII and tab paths unquoted.
 */
function commitNumstat() {
  let parentArgs = [];
  try {
    parentArgs = parentArgv();
  } catch {
    // Neither /proc nor ps (native Windows): an amend is judged by its staged change only.
  }
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8' });
  let base = [];
  if (isAmend(parentArgs)) {
    try {
      base = [git('rev-parse', '--verify', '-q', 'HEAD^').trim()];
    } catch {
      base = [EMPTY_TREE];
    }
  }
  return git('diff', '--cached', '--numstat', '--no-renames', '-z', ...base)
    .split('\0')
    .filter(Boolean)
    .map((record) => record.replaceAll('\n', '?'))
    .join('\n');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const message = fs.readFileSync(process.argv[2], 'utf8');
  let numstat;
  try {
    numstat = commitNumstat();
  } catch (error) {
    console.error(
      `check-commit-msg: could not read the commit's diff, so it cannot check the Verified/Spec lines: ${error.message}`,
    );
    process.exit(1);
  }
  const problem =
    subjectProblem(message) ??
    verifiedProblem(message, codeLinesChanged(numstat)) ??
    specProblem(message, specFacts(numstat));
  if (problem) {
    console.error(problem);
    process.exit(1);
  }
}
