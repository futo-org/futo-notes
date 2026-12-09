import { Buffer } from 'node:buffer';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { certificateHash, installedSigners, signerMismatch } from './android-signer.mjs';

// pc_0789b133bd70: a dev app another host signed failed the install only after the cold build.
describe('signerMismatch', () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'signer-'));
  afterAll(() => rmSync(dir, { recursive: true, force: true }));
  const keystore = path.join(dir, 'debug.keystore');
  writeFileSync(keystore, '');
  const der = Buffer.from([0x30, 0x82, 0xff, 0x01]);
  const device = (dumpsys) => (command) => (command === 'adb' ? dumpsys : der);
  const dumpsys = (hash) =>
    `    signatures=PackageSignatures{34f9414 version:2, signatures:[${hash}], past signatures:[]}\n`;

  it("hashes a certificate as Android's Signature.hashCode prints it", () => {
    // Java's Arrays.hashCode: h = 31h + b over signed bytes, from 1.
    expect(certificateHash(Buffer.from([1]))).toBe('20');
    expect(certificateHash(Buffer.from([0xff]))).toBe('1e');
    expect(installedSigners(dumpsys('62cc4725, 1a'))).toEqual(['62cc4725', '1a']);
    expect(installedSigners('Unable to find package: com.futo.notes.dev')).toBeNull();
  });

  it('refuses an install signed by another key and names the way out', () => {
    const error = signerMismatch({
      serial: 'P7A',
      keystore,
      execFile: device(dumpsys('deadbeef')),
    });
    expect(error).toMatch(/P7A has a com\.futo\.notes\.dev signed by another key/);
    expect(error).toMatch(/INSTALL_FAILED_UPDATE_INCOMPATIBLE/);
  });

  it('lets this host update its own install, or one that is not there', () => {
    const ours = certificateHash(der);
    expect(signerMismatch({ keystore, execFile: device(dumpsys(ours)) })).toBeNull();
    expect(signerMismatch({ keystore, execFile: device('Unable to find package') })).toBeNull();
  });
});
