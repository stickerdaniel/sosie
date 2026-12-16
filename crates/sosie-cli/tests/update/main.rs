#![forbid(unsafe_code)]

#[path = "../../src/main.rs"]
mod standalone;

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    if ["SOSIE_TEST_ROOT", "SOSIE_INSTALL_DIR"]
        .into_iter()
        .any(|key| std::env::var_os(key).is_some())
    {
        return standalone::main();
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .arg("tests/update/verify.py")
        .arg(std::env::current_exe().unwrap())
        .arg(env!("CARGO_BIN_EXE_sosie"))
        .arg(env!("CARGO_TARGET_TMPDIR"))
        .env("CARGO", env!("CARGO"))
        .status()
        .unwrap();
    assert!(status.success());
    ExitCode::SUCCESS
}
