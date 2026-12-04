// Validates a commit subject: `type(scope): imperative summary`, scope optional.
//   node scripts/check-commit-msg.mjs <message-file>   (.githooks/commit-msg)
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

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const problem = subjectProblem(fs.readFileSync(process.argv[2], 'utf8'));
  if (problem) {
    console.error(problem);
    process.exit(1);
  }
}
