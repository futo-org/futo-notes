#!/usr/bin/env node
// Print this checkout's desktop dev log: the latest `just tauri-dev --log` launch's Rust log lines and
// webview console (`[webview]` lines). The debug app writes it into the data dir tauri-dev.mjs
// gives it (apps/tauri/src-tauri/src/dev_log_file.rs); this side resolves it through
// lib/dev-instance-paths.mjs.
//
// Node rather than `tail`, because the launcher also runs in the Windows VM. The default prints
// the run so far and exits, so an agent's call never hangs; --follow keeps printing, and starts
// over when a relaunch replaces the file.
import { execFileSync } from 'node:child_process';
import { closeSync, existsSync, fstatSync, openSync, readSync, statSync } from 'node:fs';

import { devLogFile } from './lib/dev-instance-paths.mjs';

const USAGE = `Usage: just desktop-logs [--follow]

Prints this checkout's latest \`just tauri-dev --log\` run: the app's Rust log lines and its webview
console (lines starting [webview]).

  --follow   keep printing as the app writes; a relaunch starts the output over
`;

const FOLLOW_POLL_MILLISECONDS = 250;

function printNewBytes(descriptor, offset) {
  const size = fstatSync(descriptor).size;
  if (size <= offset) return offset;
  const bytes = Buffer.alloc(size - offset);
  const bytesRead = readSync(descriptor, bytes, 0, bytes.length, offset);
  process.stdout.write(bytes.subarray(0, bytesRead));
  return offset + bytesRead;
}

function isReplaced(logFile, descriptor) {
  try {
    return statSync(logFile).ino !== fstatSync(descriptor).ino;
  } catch {
    return false;
  }
}

// The open descriptor keeps the old run's file alive, so a relaunch's new file cannot reuse its
// inode, and comparing inodes is enough to see it.
function followDevLog(logFile, startDescriptor, startOffset) {
  let descriptor = startDescriptor;
  let offset = startOffset;
  setInterval(() => {
    if (isReplaced(logFile, descriptor)) {
      let newRunDescriptor;
      try {
        newRunDescriptor = openSync(logFile, 'r');
      } catch {
        return;
      }
      printNewBytes(descriptor, offset);
      closeSync(descriptor);
      process.stderr.write('[desktop-logs] the app was relaunched; this is the new run\n');
      descriptor = newRunDescriptor;
      offset = 0;
    }
    offset = printNewBytes(descriptor, offset);
  }, FOLLOW_POLL_MILLISECONDS);
}

// A reader that stops early (`| head`) is not an error.
process.stdout.on('error', (error) => {
  if (error.code !== 'EPIPE') throw error;
  process.exit(0);
});

const options = process.argv.slice(2);
if (options.includes('-h') || options.includes('--help')) {
  console.log(USAGE);
  process.exit(0);
}
const unknownOption = options.find((option) => option !== '--follow');
if (unknownOption) {
  console.error(`Unknown option: ${unknownOption}\n\n${USAGE}`);
  process.exit(1);
}

const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim();
const logFile = devLogFile(root);
if (!existsSync(logFile)) {
  console.error(`No desktop dev log: ${logFile}`);
  console.error('Only a launch with `just tauri-dev --log` from this checkout writes one.');
  process.exit(1);
}

const descriptor = openSync(logFile, 'r');
const offset = printNewBytes(descriptor, 0);
if (options.includes('--follow')) followDevLog(logFile, descriptor, offset);
else closeSync(descriptor);
