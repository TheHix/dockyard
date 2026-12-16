#[cfg(any(target_os = "macos", feature = "check-ui", test))]
mod model;
#[cfg(any(target_os = "macos", feature = "check-ui"))]
mod ui;
#[cfg(any(target_os = "macos", feature = "check-ui"))]
fn main() {
    ui::launch()
}
#[cfg(not(any(target_os = "macos", feature = "check-ui")))]
fn main() {
    eprintln!("The desktop prototype requires macOS.")
}
