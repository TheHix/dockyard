pub const SERVERS: &str = "Servers";
pub const LOCAL: &str = "On my Mac";
pub const QUEUE: &str = "Transfers";
pub const CANCEL: &str = "Cancel";
pub const IDLE: &str = "Ready";
pub const PREVIEW: &str = "Preview";
pub const SHOW: &str = "Show Mac";
pub const HIDE: &str = "Hide Mac";
pub const GRID: &str = "Grid";
pub const LIST: &str = "List";
pub const UPLOAD: &str = "Upload";
pub const DOWNLOAD: &str = "Download";
pub const EMPTY: &str = "Drop files here";
pub const LIMIT: &str = "Choose up to 64 files.";
pub const REVIEW: &str = "Check the destination before retrying.";
pub const FAILED: &str = "Could not refresh files. Check the connection and permissions.";
pub const CANCELLED: &str = "Transfer cancelled.";
pub const HOST: &str = "Host key mismatch. Connection stopped.";
pub const BINARY: &str = "Preview unavailable";
pub const DISMISS: &str = "Dismiss";
pub const STUDIO: &str = "Studio · Demo";
pub const ARCHIVE: &str = "Archive · Demo";
pub fn summary(done: usize, skip: usize, upload: bool) -> String {
    let verb = if upload { "uploaded" } else { "downloaded" };
    format!("{done} {verb}. {skip} skipped.")
}
pub const RESUME: &str = "Resume";
pub const CLEAR: &str = "Clear queue";
pub const CHECK: &str = "Review file";
pub const MATCHED: &str = "The copy matches the expected content.";
pub const CONFLICT: &str = "The file or queue changed. Check the selection before continuing.";
pub const BUSY: &str = "Resume or clear the current queue first.";
