pub fn is_crash_report_name(name: &str) -> bool {
    let Some(report) = name
        .strip_prefix("crash-")
        .and_then(|name| name.strip_suffix(".json"))
    else {
        return false;
    };
    let report = report.strip_prefix('-').unwrap_or(report);
    let (timestamp, suffix) = report
        .split_once('-')
        .map_or((report, None), |(timestamp, suffix)| {
            (timestamp, Some(suffix))
        });
    is_decimal(timestamp) && suffix.is_none_or(is_crash_report_suffix)
}

fn is_crash_report_suffix(suffix: &str) -> bool {
    if suffix == "rust-panic" {
        return true;
    }
    if let Some(number) = suffix
        .strip_prefix("rust-panic-")
        .or_else(|| suffix.strip_prefix("exit-"))
    {
        return is_decimal(number);
    }
    let Some((session, code)) = suffix.split_once('-') else {
        return false;
    };
    let uuid_prefix = session.len() == 8 && session.bytes().all(|byte| byte.is_ascii_hexdigit());
    if uuid_prefix
        && matches!(
            code,
            "SIGABRT" | "SIGSEGV" | "SIGBUS" | "SIGILL" | "SIGFPE" | "SIGTRAP" | "exception"
        )
    {
        return true;
    }
    (uuid_prefix || session == "nosessio")
        && (1..=4).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
}

fn is_decimal(number: &str) -> bool {
    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::is_crash_report_name;

    #[test]
    fn recognizes_crash_report_writers() {
        for name in [
            "crash-946684800000.json",
            "crash-10000000000000-exit-123.json",
            "crash--1.json",
            "crash--1-ABCDEF12-SIGBUS.json",
            "crash-1700000000000.json",
            "crash-1700000000000-rust-panic-1.json",
            "crash-1700000000000-rust-panic.json",
            "crash-1700000000000-exit-123.json",
            "crash-1700000000000-ABCDEF12-SIGBUS.json",
            "crash-1700000000000-ABCDEF12-exception.json",
            "crash-1700000000000-abcdef12-m81z.json",
            "crash-1700000000000-nosessio-0.json",
        ] {
            assert!(is_crash_report_name(name), "{name}");
        }
        for name in [
            "crash-1700000000000-personal-backup.json",
            "crash-1700000000000-rust-panic-oops.json",
            "crash-1700000000000-exit-two.json",
            "crash-1700000000000-ABCDEF12-SIGSTOP.json",
            "crash-1700000000000-abcdef12-abcde.json",
            "crash-1700000000000-nosessio-exception.json",
        ] {
            assert!(!is_crash_report_name(name), "{name}");
        }
    }
}
