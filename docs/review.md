# Review Dockyard 0.1

Use only synthetic files and disposable servers. The app is a development build. Keep the test key and state outside the transfer folders.

## Test a connection

Follow [Connect from the app](../README.md#connect-from-the-app) with a disposable account. Verify that unknown hosts require a fingerprint decision before authentication. Go back and confirm that the form keeps its values. Compare with the server administrator's fingerprint. On a mismatch stop. Reconnecting to a previously trusted address with a changed host key must fail.

## Verify restart and independent navigation

Run `scripts/openssh.sh --ui-check` for two separate GPUI test processes against one loopback server. The first accepts a verified fixture fingerprint and sends a PNG. The second restores the saved settings, reconnects, visits two levels on each side, transfers both ways and forgets the profile. The separate `--local-check` contract covers blocked links, unsafe paths and pending transfers.

For manual review, connect to a disposable server from the setup form. Quit and reopen the app. Check the saved entry before connecting. Navigate both panes, test a parent breadcrumb, use Back and Forward, then verify the source and destination bytes. Forget the entry and confirm it stays absent after restarting.

## Try Finder on a Mac

Follow [Test without your own server](../README.md#test-without-your-own-server). Check the two existing photos before dragging all 24 onto Loopback. Wait for 22 uploads and two skips. Try list and grid, keyboard selection, preview and a repeated drop. Close the window and check the terminal verification. Test VoiceOver, Reduce Transparency and sleep separately. The automated GPUI window exercises input and drag events without controlling Finder.

## Check recursive transfers

Run `scripts/openssh.sh --local-check` for both directions, scan cancellation, interruption during a file, restart, resume and blocked paths. Run `scripts/openssh.sh --ui-check` for GPUI pointer drags in both directions. Both commands use disposable data.

On a Mac, drag a synthetic tree containing an empty folder, a nested file and a duplicate into the opposite pane. Check the original bytes, skipped paths and empty folder. Repeat in reverse. Cancel a long transfer, reconnect in the same folders and resume. Also drag from Finder into the server pane and check the destination. Avoid concurrent edits.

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

Repeat the four desktop arguments for more test profiles. Use distinct profile filenames. Choose up to 64 files or folders. Each file may be up to 32 MiB. Existing names are skipped. Escape or Ctrl-C requests cancellation between blocks. After sleep or a restart, inspect the saved queue. Resume only if the paths still match. If a final reply is missing, choose **Review file** or use review-upload or review-download with one name. For nested items use review-item with the queue ID. Only a matching SHA-256 clears uncertainty. Clearing the queue leaves this protection in place.

Set DOCKYARD_EDITOR to the absolute path of a trusted blocking editor before opening the desktop. Select a server text file up to 1 MiB and choose **Edit local copy**. Close the editor, review the diff and upload a separate copy. Modify the server original before confirming to exercise a conflict. The private draft stays at the displayed path. Remove it when finished.

Read the [risk and verification notes](progress.md) before owner review.
