use std::{io, process::Command};
fn run(line: &str) -> io::Result<()> {
    let mut args = line.split_whitespace();
    let status = Command::new(args.next().ok_or(io::ErrorKind::InvalidInput)?)
        .args(args)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(line.to_owned()));
    }
    Ok(())
}
fn main() -> io::Result<()> {
    const DEMO: &str = "cargo run --locked --quiet -p dockyard -- demo";
    match std::env::args().nth(1).as_deref() {
        Some("doctor") => {
            for cmd in [
                "rustc -V",
                "cargo -V",
                "cargo fmt --version",
                "cargo clippy --version",
                "ssh -V",
            ] {
                run(cmd)?
            }
            Ok(())
        }
        Some("demo") => run(DEMO),
        Some("check") => {
            for cmd in [
                "cargo fmt --all -- --check",
                "cargo clippy --workspace --locked --all-targets -- -D warnings",
                "cargo test --workspace --locked",
                DEMO,
            ] {
                run(cmd)?
            }
            Ok(())
        }
        _ => Err(io::Error::other("Use doctor, demo, or check.")),
    }
}
