// `case "$*" in` arms for a stub adb (sh) whose emulators have finished booting: the answers
// ensureAvd's boot wait reads before it hands out an emulator adb already lists
// (sys.boot_completed, the package service, a package-installer session). Put them before the
// stub's catch-all arm.
export const BOOTED_EMULATOR_ADB_CASES = [
  `  *" shell getprop sys.boot_completed") echo 1 ;;`,
  `  *" shell service check package") echo 'Service package: found' ;;`,
  `  *" shell pm install-create") echo 'Success: created install session [1]' ;;`,
  `  *" shell pm install-abandon 1") echo Success ;;`,
].join('\n');
