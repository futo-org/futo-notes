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

/** Changed code lines in a `git diff --numstat` listing, ignoring docs, data and lockfiles. */
export function codeLinesChanged(numstat) {
  return numstat
    .split('\n')
    .map((line) => line.split('\t'))
    .filter(([added, removed, file]) => file && !NOT_CODE.test(file) && added !== '-')
    .reduce((sum, [added, removed]) => sum + Number(added) + Number(removed), 0);
}

/** A nontrivial code commit says how it was verified, on a `Verified:` line. */
export function verifiedProblem(message, codeLines) {
  const subject = message.split('\n').find((line) => line.trim() && !line.startsWith('#')) ?? '';
  if (!NEEDS_VERIFIED.test(subject) || codeLines <= VERIFIED_THRESHOLD) return null;
  if (/^Verified:\s*\S/m.test(message)) return null;
  return `This ${subject.split(/[(:]/)[0]} commit changes ${codeLines} lines of code: its body must name the exact failure (pipeline number, error string), the root cause, and end with a \`Verified:\` line listing the commands you ran and their results.`;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const message = fs.readFileSync(process.argv[2], 'utf8');
  let numstat = '';
  try {
    numstat = execFileSync('git', ['diff', '--cached', '--numstat'], { encoding: 'utf8' });
  } catch {
    numstat = '';
  }
  const problem = subjectProblem(message) ?? verifiedProblem(message, codeLinesChanged(numstat));
  if (problem) {
    console.error(problem);
    process.exit(1);
  }
}
