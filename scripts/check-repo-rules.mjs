// Mechanical repo rules that used to live only as prose in AGENTS.md. Each rule's
// `why` is the documentation: it is printed with every violation, so the rule
// needs no paragraph anywhere else.
//
//   node scripts/check-repo-rules.mjs   (pnpm run check:repo-rules)

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const INVISIBLE = new RegExp(
  `[${['0085', '2028', '2029', '205F', '200B', 'FEFF'].map((hex) => String.fromCharCode(parseInt(hex, 16))).join('')}]`,
  'g',
);

const SOURCE_EXTENSIONS = /\.(ts|js|mjs|cjs|svelte|rs|swift|kt|kts|sh|py)$/;

export const RULES = [
  {
    id: 'svelte5-runes-only',
    why: 'Svelte 5 runes only: no svelte/store, createEventDispatcher or on:event directives. Use $state/$derived/$effect, onclick= attributes and callback props.',
    applies: (file) => /^(src|packages)\/.*\.(svelte|ts)$/.test(file),
    find: (text, file) =>
      matches(
        text,
        /(from\s+|import\s*\(\s*)['"]svelte\/store['"]|\bcreateEventDispatcher\b/g,
      ).concat(file.endsWith('.svelte') ? matches(text, /\son:[a-z]+(\|[a-z|]+)?=/g) : []),
  },
  {
    id: 'no-plan-citations',
    why: 'Code, config and agent docs never cite docs/plan paths: a plan is deleted when it ships, so the citation goes dead. Say what the code does instead.',
    applies: (file) =>
      !file.startsWith('docs/') &&
      file !== '.papercuts.jsonl' &&
      !/check-repo-rules(\.test)?\.mjs$/.test(file),
    find: (text) => matches(text, /docs\/plan\//g),
  },
  {
    id: 'literal-invisible-characters',
    why: 'Write exotic whitespace (U+0085, U+2028, U+2029, U+205F, U+200B, U+FEFF) as an escape like \\u0085, never literally: the agent file tools silently turn the literal into a plain space.',
    applies: (file) => SOURCE_EXTENSIONS.test(file),
    find: (text) => matches(text, INVISIBLE),
  },
  {
    id: 'editor-spec-no-gaps',
    why: 'The editor spec states what the editor does (maintainer decision #264). It carries no "> **Gap" notes: fix the behavior, or state what the editor does.',
    applies: (file) => /^docs\/spec\/editor(\.md$|\/.*\.md$)/.test(file),
    find: (text) => matches(text, /> \*\*Gap/g),
  },
];

function matches(text, re) {
  const out = [];
  for (const m of text.matchAll(re)) out.push(text.slice(0, m.index).split('\n').length);
  return out;
}

export function checkFiles(files, read) {
  const violations = [];
  for (const rule of RULES) {
    for (const file of files) {
      if (!rule.applies(file)) continue;
      const text = read(file);
      if (text === null) continue;
      for (const line of rule.find(text, file)) violations.push({ rule, file, line });
    }
  }
  return violations;
}

function main() {
  const files = execFileSync('git', ['ls-files', '-z'], { cwd: ROOT, encoding: 'utf8' })
    .split('\0')
    .filter(Boolean);
  const read = (file) => {
    try {
      return fs.readFileSync(path.join(ROOT, file), 'utf8');
    } catch {
      return null;
    }
  };
  const violations = checkFiles(files, read);
  if (violations.length === 0) {
    console.log(`check-repo-rules: ${RULES.length} rules, ${files.length} files, no violations`);
    return;
  }
  const byRule = new Map();
  for (const v of violations) byRule.set(v.rule, [...(byRule.get(v.rule) ?? []), v]);
  for (const [rule, list] of byRule) {
    console.error(`\n✗ ${rule.id}: ${rule.why}`);
    for (const v of list) console.error(`    ${v.file}:${v.line}`);
  }
  process.exit(1);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) main();
