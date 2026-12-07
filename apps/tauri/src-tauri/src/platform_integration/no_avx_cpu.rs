//! WebKitGTK 2.52 on an x86-64 CPU without AVX (GitHub #67).
//!
//! From WebKitGTK 2.51.4 through 2.52, JavaScriptCore's JIT probe saves the vector registers
//! with the AVX instruction `vmovaps` on every x86-64 CPU (webkit.org/b/306004, fixed in 2.53.1
//! and 2.54.0). On a CPU without AVX, a Pentium or Celeron among them, the web process dies with
//! an illegal instruction the first time it runs that probe. The desktop editor is WebAssembly,
//! so opening a note killed the page: its tab appeared, its content never loaded, and the window
//! stopped answering (or showed no note when launched with a note path). 1.9.4, with no
//! WebAssembly, never reached the probe. Reproduced with the web process on an emulated CPU
//! without AVX; the reporter's CPU is not confirmed.
//!
//! In a release build (no assertions, no debug options), only three WebAssembly paths reach the
//! probe in 2.52: the interpreter entering BBQ (the first WebAssembly JIT tier) in the middle of
//! a loop, BBQ attempting to enter OMG (the optimizing tier) in the middle of a loop, and OMG
//! code catching an exception. Switching off OMG and the interpreter's loop entry closes all
//! three, and keeps the JavaScript JIT and BBQ. A value the user set for either option wins.

/// The JavaScriptCore options, read from the environment by the web process as it starts.
const JSC_OPTIONS: [(&str, &str); 2] = [("JSC_useOMGJIT", "0"), ("JSC_useWasmIPIntLoopOSR", "0")];

pub(crate) fn avoid_webkit_avx_crash() {
    if !needs_avx_workaround(webkit_version(), cpu_lacks_avx()) {
        return;
    }
    for (name, value) in JSC_OPTIONS {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
        }
    }
}

/// The WebKitGTK the process loaded, as (major, minor, micro).
fn webkit_version() -> (u32, u32, u32) {
    // SAFETY: these return constants compiled into libwebkit2gtk and need no GTK state.
    unsafe {
        (
            webkit2gtk::ffi::webkit_get_major_version(),
            webkit2gtk::ffi::webkit_get_minor_version(),
            webkit2gtk::ffi::webkit_get_micro_version(),
        )
    }
}

/// The broken probe is x86-64 code; other architectures never run it.
#[cfg(target_arch = "x86_64")]
fn cpu_lacks_avx() -> bool {
    !std::arch::is_x86_feature_detected!("avx")
}

#[cfg(not(target_arch = "x86_64"))]
fn cpu_lacks_avx() -> bool {
    false
}

/// Every 2.52, and the 2.51 development releases from 2.51.4 that carried the bug into it.
fn needs_avx_workaround(version: (u32, u32, u32), cpu_lacks_avx: bool) -> bool {
    cpu_lacks_avx && matches!(version, (2, 52, _) | (2, 51, 4..))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_webkit_2_52_without_avx_needs_the_workaround() {
        // GitHub #67: 2.52.6 on a CPU without AVX killed the web process opening a note.
        assert!(needs_avx_workaround((2, 52, 6), true));
        assert!(needs_avx_workaround((2, 51, 4), true));
        assert!(!needs_avx_workaround((2, 52, 6), false));
        assert!(!needs_avx_workaround((2, 51, 3), true));
        assert!(!needs_avx_workaround((2, 50, 4), true));
        assert!(!needs_avx_workaround((2, 53, 1), true));
        assert!(!needs_avx_workaround((2, 54, 0), true));
    }
}
