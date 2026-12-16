#[cfg(any(target_os = "macos", feature = "check-ui"))]
mod ui;
#[cfg(any(target_os = "macos", feature = "check-ui"))]
fn main() {
    #[cfg(feature = "finder-review")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify-bundle")) {
        if let Err(problem) = verify_bundle() {
            eprintln!("Bundle check failed: {problem:?}");
            std::process::exit(1);
        }
        println!("22 photos uploaded. 2 skipped. All 48 files verified.");
        return;
    }
    ui::launch()
}
#[cfg(not(any(target_os = "macos", feature = "check-ui")))]
fn main() {
    eprintln!("The desktop prototype requires macOS.")
}

#[cfg(all(
    feature = "finder-review",
    any(target_os = "macos", feature = "check-ui")
))]
fn verify_bundle() -> Result<(), dockyard_core::Problem> {
    use dockyard_core::{Cancel, Problem};
    use dockyard_desktop::model::{Request, Site};
    let site = Site::demo("Studio")?;
    let run = |request| site.run(request, Cancel::default());
    let initial = run(Request::Refresh)?;
    let paths = initial.files[0]
        .iter()
        .map(|name| site.local.join(name.as_str()))
        .collect();
    let result = run(Request::Batch {
        upload: true,
        paths,
    })?;
    if (result.completed, result.skipped) != (22, 2) || result.stopped.is_some() {
        return Err(Problem::Conflict);
    }
    run(Request::VerifyDemo)?;
    Ok(())
}
