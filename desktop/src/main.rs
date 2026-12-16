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
        println!("Native text backend verified.");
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
    use dockyard_core::Problem;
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
    let args: Vec<_> = std::env::args_os()
        .skip(2)
        .map(std::path::PathBuf::from)
        .collect();
    if !args.is_empty() {
        let site = dockyard_desktop::model::Site::connected(&args)?;
        let snapshot = site.run(
            dockyard_desktop::model::Request::Refresh,
            dockyard_core::Cancel::default(),
        )?;
        println!(
            "SFTP listing verified. Remote files: {}",
            snapshot.files[1].len()
        );
    }
    println!("UI font verified at 16 px. i = {narrow:?}, W = {wide:?}");
    Ok(())
}
