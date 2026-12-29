use std::process::Command;

#[test]
fn controller_requires_database_url() {
    let output = Command::new(env!("CARGO_BIN_EXE_aster-controller"))
        .env_clear()
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("DATABASE_URL is required"));
}
