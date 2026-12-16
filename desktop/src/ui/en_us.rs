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
pub const LIMIT: &str = "Choose up to 64 files or folders.";
pub const REVIEW: &str = "Check the destination before retrying.";
pub const FAILED: &str = "Could not refresh files. Check the connection and permissions.";
pub const CANCELLED: &str = "Transfer cancelled.";
pub const HOST: &str = "Host key mismatch. Connection stopped.";
pub const BINARY: &str = "Preview unavailable";
pub const DISMISS: &str = "Dismiss";
pub fn summary(done: usize, folders: usize, skip: usize, upload: bool) -> String {
    let verb = if upload { "uploaded" } else { "downloaded" };
    if folders > 0 {
        format!("{done} files {verb} · {folders} folders · {skip} skipped")
    } else {
        format!("{done} {verb}. {skip} skipped.")
    }
}
pub const RESUME: &str = "Resume";
pub const CLEAR: &str = "Clear queue";
pub const CHECK: &str = "Review file";
pub const MATCHED: &str = "The copy matches the expected content.";
pub const CONFLICT: &str = "The file or queue changed. Check the selection before continuing.";
pub const BUSY: &str = "Resume or clear the current queue first.";
pub const EDIT: &str = "Edit local copy";
pub const EDITOR: &str = "Set DOCKYARD_EDITOR to the full path of a blocking text editor.";
pub const UNCHANGED: &str = "No changes.";
pub const SAVE_COPY: &str = "Upload copy";
pub const KEEP: &str = "Keep on Mac";
pub const TEXT_ONLY: &str = "Choose a UTF-8 text file up to 1 MiB.";
pub const EDIT_CONFLICT: &str = "The server file changed. Your local edit is still available.";
pub const LOCAL_EDIT: &str = "Local copy";
pub const SAMPLES_ONLY: &str = "Drop the PNGs from the test folder that opened in Finder.";
pub const ADD: &str = "Add server";
pub const REFRESH: &str = "Refresh";
pub const AUTH: &str =
    "Check the username and private key permissions. For a locked key, use SSH agent.";
pub const HOSTNAME: &str = "Host";
pub const PORT: &str = "Port";
pub const USER: &str = "Username";
pub const KEY: &str = "Choose private key";
pub const AGENT: &str = "Use SSH agent";
pub const FOLDER: &str = "Choose local folder";
pub const CONNECT: &str = "Connect";
pub const CHECKING: &str = "Connecting…";
pub const TRUST: &str = "Trust and connect";
pub const BACK: &str = "Back";
pub const VERIFY_HOST: &str = "Verify the server key";
pub const ADVICE: &str = "Compare this SHA-256 fingerprint with one from your server administrator. Only continue if the two match. Dockyard remembers the verified fingerprint on this Mac.";
pub const SETUP: &str = "Connect to an SFTP server";
pub const INTRO: &str =
    "Choose a local folder for uploads and downloads. Your private key stays on this Mac.";
pub const KEY_HINT: &str =
    "Press ⌘⇧G in the file picker to open ~/.ssh. Use SSH agent for a passphrase-protected key.";
pub const MISSING: &str =
    "Enter a host, port and username. Choose a key or agent and a local folder.";
pub const UNREACHABLE: &str = "Could not connect. Check the host, port, network and SFTP access.";
pub const STORAGE: &str = "Check Dockyard permissions and saved profiles in Application Support. See README for recovery.";
pub const INVALID: &str = "Check the address, port, username and folders. The server folder must not allow group or public writes.";
pub const SAVED: &str = "Saved servers";
pub const FORGET: &str = "Forget";
pub const CONFIRM_FORGET: &str = "Confirm removal";
pub const REMEMBER: &str = "Dockyard saves connection details on this Mac after sign-in. Your private key stays in its original location.";
pub const CANNOT_OPEN: &str =
    "Could not open this folder. Check its permissions and try refreshing.";
pub const OPEN_QUEUE: &str = "Open pending transfers in";
pub const TREE_LIMIT: &str = "Choose fewer items. A batch supports 10,000 entries and 64 levels.";
pub const TOO_LARGE: &str = "Choose files up to 32 MiB each.";
pub const KEPT: &str = "Existing items kept · first 20 paths";
pub const STOPPING: &str = "Stopping…";
pub fn progress(p: &dockyard_sftp::Progress) -> String {
    match p {
        dockyard_sftp::Progress::Scanning(n) => format!("Scanning · {n} items"),
        dockyard_sftp::Progress::Copying {
            index,
            total,
            path,
            bytes,
            ..
        } => format!(
            "{} of {total}  ·  {} KiB  ·  {}",
            index + 1,
            bytes.div_ceil(1024),
            path.display()
        ),
    }
}
