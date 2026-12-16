# Dockyard

Dockyard 0.1 is an SFTP client for macOS. It opens on a connection form. All transfers go through SSH. This is an early development build for use with disposable servers and test data.

## Connect from the app

Extract the Apple Silicon ZIP from the Finder review workflow on macOS 13 or later and open Dockyard.app. You don't need Rust for this build. The app has an ad hoc signature and has not been notarized. macOS may block the first launch.

1. Enter the host name or IP address, port (usually 22) and username.
2. Choose a private key file with owner-only permissions. Press Command-Shift-G in the picker to reach `~/.ssh`. For an encrypted key, use **Use SSH agent** with the unlocked identity first in the agent.
3. Choose a local transfer folder outside `.ssh` and click **Connect**.
4. Compare the SHA-256 fingerprint with one obtained independently from the server administrator. If they match, choose **Trust and connect**. A changed fingerprint blocks authentication.
5. Drag files between panes or select a file and choose **Upload** or **Download**. Existing files are skipped. Use **Refresh** to see external changes. **Add server** opens another connection in this session.

Dockyard remembers host fingerprints and the transfer journal under `~/Library/Application Support/Dockyard`. Server entries last until you quit. It does not copy your private key or store a passphrase. Reconnect with the same account and folder to review a pending queue.

Transfers use the SFTP account's starting directory and one chosen local folder. Only regular files are listed. Directory navigation, recursive copies and jump hosts are outside this build. The starting directory must not be writable by group or others. A batch can include up to 64 files of up to 32 MiB each.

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
