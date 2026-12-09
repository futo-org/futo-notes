// Refuse `just android-native` before its Rust and Gradle build when the device already holds a
// com.futo.notes.dev signed by another key: a debug build signs with this host's
// ~/.android/debug.keystore, so the install at the end would fail
// INSTALL_FAILED_UPDATE_INCOMPATIBLE after a cold build (pc_0789b133bd70). Never uninstalls:
// that deletes the dev app's data, notes in app storage included.
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const PACKAGE = 'com.futo.notes.dev';

// How `dumpsys package` names a signing certificate: Signature.hashCode(), which is
// Arrays.hashCode over the certificate's DER bytes, in hex.
export function certificateHash(der) {
  let hash = 1;
  for (const byte of der) hash = (Math.imul(31, hash) + ((byte << 24) >> 24)) | 0;
  return (hash >>> 0).toString(16);
}

// The installed package's certificate hashes, or null when it is not installed.
export function installedSigners(dumpsys) {
  const match = /signatures=PackageSignatures\{[^}]*?\bsignatures:\[([0-9a-f, ]*)\]/.exec(dumpsys);
  return match ? match[1].split(/,\s*/).filter(Boolean) : null;
}

function debugKeystore() {
  const home = process.env.ANDROID_USER_HOME || path.join(os.homedir(), '.android');
  return path.join(home, 'debug.keystore');
}

// Why this host cannot update the installed dev app, or null when it can (or cannot tell).
export function signerMismatch({
  serial = process.env.ANDROID_SERIAL,
  keystore = debugKeystore(),
  execFile = execFileSync,
} = {}) {
  // A host with no debug keystore yet gets a new one from Gradle: nothing to compare.
  if (!existsSync(keystore)) return null;
  const options = { stdio: ['ignore', 'pipe', 'pipe'], timeout: 15_000 };
  const device = serial ? ['-s', serial] : [];
  const dumpsys = execFile('adb', [...device, 'shell', 'dumpsys', 'package', PACKAGE], {
    ...options,
    encoding: 'utf8',
  });
  const installed = installedSigners(dumpsys);
  if (!installed) return null;
  const keytool = process.env.JAVA_HOME
    ? path.join(process.env.JAVA_HOME, 'bin', 'keytool')
    : 'keytool';
  const der = execFile(
    keytool,
    ['-exportcert', '-alias', 'androiddebugkey', '-keystore', keystore, '-storepass', 'android'],
    options,
  );
  const ours = certificateHash(der);
  if (installed.includes(ours)) return null;
  return (
    `${serial || 'the device'} has a ${PACKAGE} signed by another key (certificate ${installed.join(', ')}, ` +
    `this host's ${keystore} is ${ours}): installing over it fails INSTALL_FAILED_UPDATE_INCOMPATIBLE. ` +
    'Build on the host that signed it, or, only if its data does not matter (uninstalling deletes ' +
    `the dev app's notes in app storage), adb uninstall ${PACKAGE} and run this again.`
  );
}

if (import.meta.main) {
  let mismatch;
  try {
    mismatch = signerMismatch();
  } catch (error) {
    // A check that cannot run costs nothing but the early warning: say so, and build.
    console.error(`note: could not compare the installed dev app's signer: ${error.message}`);
  }
  if (mismatch) {
    console.error(mismatch);
    process.exit(1);
  }
}
