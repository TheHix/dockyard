# Dockyard

Dockyard 0.1 is an SFTP client for macOS. It opens on a connection form. All transfers go through SSH. This is an early development build for use with disposable servers and test data.

## Connect from the app

Extract the Apple Silicon ZIP from the Finder review workflow on macOS 13 or later and open Dockyard.app. You don't need Rust for this build. The app has an ad hoc signature and has not been notarized. macOS may block the first launch.

1. Enter the host name or IP address, port (usually 22) and username.
2. Choose a private key file with owner-only permissions. Press Command-Shift-G in the picker to reach `~/.ssh`. For an encrypted key, use **Use SSH agent** with the unlocked identity first in the agent.
3. Choose a local transfer folder outside `.ssh` and click **Connect**.
4. Compare the SHA-256 fingerprint with one obtained independently from the server administrator. If they match, choose **Trust and connect**. A changed fingerprint blocks authentication.
5. Drag files or folders between panes or select a file and choose **Upload** or **Download**. Existing files are skipped. Use **Refresh** to see external changes. **Add server** opens another connection in this session.

## Saved servers

Dockyard saves each successful connection on this Mac. After restarting, choose an entry in **Saved servers**, review the form and click **Connect**. Dockyard waits for your click before contacting the server. Reconnecting with the same username, host and port updates the entry. **Forget** asks for confirmation and removes the saved entry. It leaves the original key, host fingerprint, active session and transfer journal alone. If you used a build before Build 4, enter those details once.

Each private JSON file under `~/Library/Application Support/Dockyard/servers-v1` contains the host, port, username, local root and either a key path or the agent setting. No key contents or passphrases are copied. The parent Dockyard directory holds the host fingerprints and transfer journal. If the saved file points through a changed link, select the original folder or key again.

### Recovery

Dockyard stops loading profiles if a file is malformed or has unsafe permissions. This prevents accidentally exposing a saved key in a transfer pane. Quit Dockyard, keep a private backup, and restore the affected JSON from a trusted copy. The directory needs owner-only access (0700) and each profile needs owner-only permissions (0600). Keep the fingerprint files and journal intact.

## Browse and transfer

Click a folder to open it. Each pane has separate back, forward and up controls. Click any parent in the path to jump there. Use Left and Right to switch panes, Up and Down to select an entry, and Return to open a folder or transfer a selected file. Backspace or Command-Up goes up one level. A new session starts at the selected local folder and the account's SFTP starting directory.

- **Upload** writes to the visible server folder. **Download** uses the current local folder. Existing names are skipped. You can drag a folder onto the other pane to copy its contents, including empty folders.
- **Open pending transfers in** takes you to the server folder for a saved queue. Confirm the local path before resuming. Downloads require the original local destination.
- Navigation stays inside each starting folder. Dockyard skips symbolic links and `.ssh` directories. Server directories must not allow group or public writes. Use trusted folders without concurrent writers. Jump hosts are outside this build.

### Copy a folder in Build 5

Drag the folder from either pane to the opposite pane. The destination is the open folder there. You can also drop folders from Finder onto the server pane. The scan counts entries before writing anything. Each batch accepts up to 64 selected items, 10,000 entries including folders and 64 levels. Each file must fit within 32 MiB.

Dockyard merges matching folders. It skips existing files and skips a branch if a file blocks its folder. Check the skipped count and the list of up to 20 conflicting paths. To keep both versions, rename the source or choose a different destination before copying again. Links and protected entries are excluded.

The bar tracks entries, with byte progress for the current file. Press **Cancel** or Escape to stop. Finished files and folders stay in place. If copying has started, **Resume** processes the remaining queue, starting the interrupted file again. If cancelled during scanning, drag again. Keep both trees unchanged until copying finishes.

## Build from source on macOS

Use a regular account with Xcode and its command line tools, current stable [Rust](https://rustup.rs/), Python 3 and the system OpenSSH tools. The first run downloads and builds dependencies, including OpenSSL.

For a new checkout in Terminal, run the following. If you already have this branch checked out, start with the last two lines.

```sh
mkdir -p ~/Documents/web/other
git clone --single-branch --branch codex/dockyard-alpha https://github.com/TheHix/dockyard.git ~/Documents/web/other/dockyard
cd ~/Documents/web/other/dockyard
cargo run --locked -p dockyard-desktop --features finder-review
```

## Test without your own server

Run `scripts/openssh.sh --local` from the checkout on a Mac. This starts a temporary SFTP server and a separate test session with disposable data.

1. Wait for the upload, skip and download checks to pass. Dockyard opens with one server named **Loopback** and two existing photos.
2. Select all 24 test PNGs in the Finder window that opens. Drag them onto the server pane. Expect 22 uploads and two skips.
3. Wait for the transfers to finish. Close Dockyard and look for **Verified all 24 originals and 24 server files** in Terminal.

The script binds OpenSSH to 127.0.0.1, pins the generated host key and uses a disposable client key. It removes the temporary folders, keys and queue when it exits. Use only the provided photos. The server starts in a test folder and runs as your account without a chroot.

For the automatic check without Finder on macOS or Linux, run `scripts/openssh.sh --local-check`. Both modes use the desktop transfer code over SFTP. Use `scripts/openssh.sh --ui-check` to exercise the connection form, trust prompt, drag and preview against OpenSSH in a GPUI test window.

## Development

Run `cargo xtask doctor` to check your tools and `cargo xtask check` for formatting, Clippy and tests.

- [Review guide](docs/review.md) covers Finder, test profiles, queue recovery and editing.
- [Progress](docs/progress.md) records verification and open risks.
- [Alpha plan](docs/alpha.md) describes the scope and design.
- [Writing guide](docs/writing.md) covers interface text and documentation.
