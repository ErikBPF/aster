use std::{process::Command, sync::OnceLock};

// Each test binary owns one browser script and checks its own assertion markers.
pub fn check(names: &[&str]) {
    static REPORT: OnceLock<std::process::Output> = OnceLock::new();
    let output = REPORT.get_or_init(|| {
        Command::new("python3")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .arg(super::BROWSER_SCRIPT)
            .env("ASTER_SERVER_BIN", env!("CARGO_BIN_EXE_aster-server"))
            .env_remove("PYTHONOPTIMIZE")
            .output()
            .expect("start browser fixture")
    });
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for name in names {
        let expected = format!("PASS {name}");
        assert_eq!(
            report.lines().filter(|line| *line == expected).count(),
            1,
            "{expected}"
        );
    }
}
