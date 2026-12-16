# Dockyard

Dockyard 0.1 is a macOS SFTP client in development. You can try both directions against a temporary OpenSSH server on your Mac without a VPS, personal credentials or Remote Login.

## Run locally on macOS

Use a regular account with Xcode and its command line tools, current stable [Rust](https://rustup.rs/), Python 3 and the system OpenSSH tools. The first run downloads and builds dependencies, including OpenSSL.

For a new checkout in Terminal, run the following. If you already have this branch checked out, start with the last two lines.

```sh
mkdir -p ~/Documents/web/other
git clone --single-branch --branch codex/dockyard-alpha https://github.com/TheHix/dockyard.git ~/Documents/web/other/dockyard
cd ~/Documents/web/other/dockyard
scripts/openssh.sh --local
```

1. Wait for the upload, skip and download checks to pass. Dockyard opens with one server named **Loopback** and two existing photos.
2. Select all 24 test PNGs in the Finder window that opens. Drag them onto the server pane. Expect 22 uploads and two skips.
3. Wait for the transfers to finish. Close Dockyard and look for **Verified all 24 originals and 24 server files** in Terminal.

The script binds OpenSSH to 127.0.0.1, pins the generated host key and uses a disposable client key. It removes the temporary folders, keys and queue when it exits. Use only the provided photos. The server starts in a test folder and runs as your account without a chroot.

For the automatic check without Finder on macOS or Linux, run `scripts/openssh.sh --local-check`. Both modes use the desktop transfer code over SFTP. The offline demo and the standalone Finder review ZIP use local copies.

## Development

Run `cargo xtask doctor` to check your tools and `cargo xtask check` for formatting, Clippy, tests and the offline transfer scenario.

- [Review guide](docs/review.md) covers the offline demo, test profiles, queue recovery and editing.
- [Progress](docs/progress.md) records verification and open risks.
- [Alpha plan](docs/alpha.md) describes the scope and design.
- [Writing guide](docs/writing.md) covers interface text and documentation.
