mod connected;
use std::process::ExitCode;
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: dockyard ACTION PROFILE AUTH STATE_DIR LOCAL_DIR [FILES...]");
        return ExitCode::from(2);
    }
    match connected::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(p) => {
            eprintln!("{}", connected::error(p));
            ExitCode::FAILURE
        }
    }
}
