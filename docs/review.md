# Review Dockyard 0.1

Use only synthetic files and disposable servers. The app is a development build. Keep the test key and state outside the transfer folders.

For a real SFTP session with Finder, use the [local launch instructions](../README.md#run-locally-on-macos). The Finder demo below works offline.

## Run the offline batch

From the checkout on codex/dockyard-alpha, use stable Rust with Cargo, rustfmt and Clippy. The Mac build also needs Xcode and its command line tools. Linux needs a C compiler, pkg-config, OpenSSL and zlib development files.

```sh
cargo xtask doctor
cargo xtask demo
cargo xtask check
```

Expect “22 photos uploaded. 2 skipped.” The CLI checks all original bytes, destination bytes and the file count in a temporary directory. The working directory stays untouched.

## Try Finder on a Mac

```sh
cargo run --locked -p dockyard-desktop -- --finder-demo
```

1. Wait for Studio · Demo to show two files. Finder opens a temporary folder with 24 synthetic PNGs. The app also prints the folder path.
2. Select all 24 files in Finder and drop them on the Studio pane. Expect 22 uploads and two skips. Choose **Verify demo**. This compares the 24 source files and 24 destination files against independent expectations, including the two different server originals.
3. Choose **Show Mac**. Switch one pane between grid and list. Use the arrow keys to select a file and inspect the preview. Drag an existing filename to the other pane and check the skip count.
4. Switch to Archive · Demo. Check focus order, VoiceOver announcements and Reduce Transparency. Restart after changing the system preference. Set DOCKYARD_OPAQUE=1 to force opaque surfaces.
5. Quit to remove the temporary folders. Repeat with a fresh launch for another clean batch.

The automated GPUI test uses a test window, synthetic pointer events and keyboard input. Finder and assistive technology still need a native session.

## Exercise SSH and recovery

On Linux with OpenSSH client and server, ssh-agent and Python 3 installed, run the following as a regular user.

```sh
scripts/openssh.sh
```

The script generates disposable keys, forces internal SFTP on loopback, runs the CLI and desktop contracts and cleans up. Expected negative cases include E_HOST_KEY, E_REVIEW and E_CONFLICT. A successful script exits with status 0. Never reuse this daemon as a service. Its working directory is not a chroot.

For a separate private lab, supply a four-line test profile. Replace the example address and pin with the fixture address and independently verified OpenSSH fingerprint.

```text
HostName 127.0.0.1
Port 41234
User fixture
Fingerprint SHA256:REPLACE_WITH_VERIFIED_FINGERPRINT
```

Use existing private directories, including one shared local state directory with mode 0700. Run the following from the repository with variables pointing to synthetic fixtures.

```sh
cargo run --locked -p dockyard-desktop -- "$PROFILE" "$KEY" "$STATE" "$LOCAL"
cargo run --locked -p dockyard -- list "$PROFILE" "$KEY" "$STATE" "$LOCAL"
cargo run --locked -p dockyard -- queue-upload "$PROFILE" "$KEY" "$STATE" "$LOCAL" photo.png
cargo run --locked -p dockyard -- queue "$PROFILE" "$KEY" "$STATE" "$LOCAL"
cargo run --locked -p dockyard -- resume "$PROFILE" "$KEY" "$STATE" "$LOCAL"
```

Repeat the four desktop arguments for more test profiles. Use distinct profile filenames. Each batch allows up to 64 regular files of up to 32 MiB each. Existing names are skipped. Escape or Ctrl-C requests cancellation between blocks. After sleep or a restart, inspect the saved queue. Resume only if the paths still match. If a final reply is missing, choose **Review file** or use review-upload or review-download with one name. Only a matching SHA-256 clears uncertainty. Clearing the queue leaves this protection in place.

Set DOCKYARD_EDITOR to the absolute path of a trusted blocking editor before opening the desktop. Select a server text file up to 1 MiB and choose **Edit local copy**. Close the editor, review the diff and upload a separate copy. Modify the server original before confirming to exercise a conflict. The private draft stays at the displayed path. Remove it when finished.

Read the [risk and verification notes](progress.md) before owner review.
