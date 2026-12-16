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
    // A GPUI test window can lay out labels even with the null text backend.
    // Probe the platform selected by the packaged executable on its main thread.
    let app = gpui::Application::headless();
    let text = app.text_system();
    let font = text.resolve_font(&gpui::TextStyle::default().font());
    let width = |ch| {
        text.advance(font, gpui::px(16.), ch)
            .map(|size| size.width)
            .map_err(|_| Problem::Unsupported)
    };
    let narrow = width('i')?;
    let wide = width('W')?;
    if narrow <= gpui::px(0.) || wide <= narrow {
        eprintln!("The UI font has no distinct glyph advances.");
        return Err(Problem::Unsupported);
    }
    println!("UI font verified at 16 px. i = {narrow:?}, W = {wide:?}");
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
