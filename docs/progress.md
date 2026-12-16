# Alpha progress

## Build 5 · Recursive folder transfers (R2)

Both panes accept folder drags from the other pane. The queue stores relative parents and folder entries. Version 3 migrates existing file queues. Conflicts preserve existing files. Cancel stops scanning or leaves remaining work for Resume.

Linux loopback tests cover both directions with 69 copied files per tree, cancellation, restart, empty folders, links and type collisions. GPUI pointer tests cover nested transfers after reconnecting. Review covered changed drag types, cancellation, destination checks and reconciliation. Finder, accessibility and concurrent path changes remain manual review items. Use trusted trees without concurrent writers.

## Build 4 · Saved servers and folder navigation (R2)

Successful GUI connections now persist in private profile files. Only an explicit Connect starts a new session. Folder history is independent in each pane. A failed navigation leaves the previous location active. Nested queue identities include the SFTP home and folder path. Root queues keep their prior identifiers.

Linux checks covered profile permissions, changed ancestors, real nested SFTP transfers, queue separation, and two GPUI processes sharing the same disposable state. The arm64 packaging job also runs both processes before artifact upload. Test the native file chooser, Finder drops, long paths, scrolling and VoiceOver on a physical Mac. SFTP path checks cannot exclude malicious concurrent replacements. Owner review remains required before merging.

The builds below describe earlier behavior.

## Build 3 · Connected first launch (R2)

The desktop and CLI use SFTP exclusively. Opening Dockyard without arguments shows setup. The first handshake reads the fingerprint before credentials. Confirmation stores a private pin and the authenticated handshake checks it again. Server entries are session-only. The ZIP job checks a listing through the extracted executable. Run `scripts/openssh.sh --ui-check` for the GPUI connection, trust, upload, preview and changed-pin path. The Linux OpenSSH and GPUI tests passed during development. Verify native pickers, first launch and the Finder drop on macOS before broader use.

## Earlier milestones

The offline commands and demo builds below are historical. See the [review guide](review.md) for current commands.

- R2 offline batch. On Linux, `cargo xtask check` passed including four model tests and a 24-file demo. It compares all source and destination bytes and fails on unexpected counts. A lost reply blocks another dispatch.

## OpenSSH and editing (R2)

Run `scripts/openssh.sh` as an unprivileged Linux user with OpenSSH server, Python 3 and Cargo. It starts a loopback-only daemon with new keys, forwarding disabled and forced internal SFTP for the test user. It uses a private directory. On sandboxes mapping / to nobody, only this temporary daemon skips the ancestor ownership check. No chroot is provided.

The CLI expects `dockyard ACTION PROFILE AUTH STATE_DIR LOCAL_DIR [FILES...]`. Use only the isolated fixture. The profile format accepts one HostName, Port, User and Fingerprint (OpenSSH SHA256 form) per line. Obtain the pin independently. All other directives including ProxyJump are rejected. AUTH takes a temporary key path, agent (first identity) or password (hidden prompt). Credentials are never saved. Use one private 0700 state directory shared by all clients on local storage.

- Use list, upload or download. Each batch accepts up to 64 regular files of up to 32 MiB each. Ctrl-C requests cancellation between blocks. A failed transfer stops the batch.
- Use review-upload or review-download with one name after an uncertain result. Only a matching SHA-256 clears the block. The journal records publication phases. Abandoned remote stages may remain after a crash.
- Use edit with a filename, a new copy name and a trusted blocking editor executable. Review the UTF-8 diff (up to 1 MiB per version). The reviewed bytes go to a new file only. The local draft stays on disk even on conflict. Remove it when finished.

Use private, stable, trusted directories with no other writers or hostile ancestors. SFTP v3 cannot atomically open with O_NOFOLLOW. A malicious writer could swap a link after lstat or replace the staged file. The client rejects group/world-writable server roots and static links. Enforce isolation server-side. The original can change between the last check and publication of the separate copy. A matching digest verifies content only. No metadata replacement, Keychain storage, password test, or real Mac recovery test yet.

Verified on Linux with `cargo xtask check` and `scripts/openssh.sh`. Tests include cancellation after one block, a competing create, mismatched pin, refusal and retry, edit conflict, an isolated SSH agent, a simulated pending journal and actual socket closure before and after publication. The relay withholds the rename reply once the destination appears. Reconnecting blocks another upload until review.

## Desktop prototype (R1 UI, R2 transfers)

On macOS run `cargo run --locked -p dockyard-desktop` for two disposable demo servers. Show Mac opens the second pane. Use independent grid and list controls, arrow keys and Enter, or drag a file across panes. A Finder drop on the server pane starts a batch immediately. Escape requests cancellation. Only use synthetic fixtures. For the connected path append `-- PROFILE KEY STATE_DIR LOCAL_DIR` with the same private state directory as the CLI. This prototype reconnects for each action. Preferences and credentials are not stored.

The GPUI view uses semantic colors and an en-US catalog. Set DOCKYARD_OPAQUE=1 to disable transparency. There are no animations. The Mac launcher reads Reduce Transparency at startup. Verify accessibility preferences, VoiceOver, Finder, sleep and restart on a Mac. PNG and JPEG have image previews. Other files use text previews when possible.

Linux checks the snapshot model and 24-file scenario in `cargo xtask check`. Run `cargo clippy --locked -p dockyard-desktop --features check-ui --all-targets -- -D warnings` for a headless GPUI type check only. Keep the locked libc version compatible with GPUI's transitive xattr 0.2.3 dependency until it no longer references ENOATTR on Linux. Use `cargo deny --locked check bans sources` to check dependency origins and wildcard requirements. Duplicate versions remain warnings.

R2 review follow-up. The desktop keeps the parsed profile for the session. Both clients filter the configured key, profile, state files and hard links on upload. Keep fixture credentials separate from transfer directories. The owner must review data integrity and CI before merge.

## CI and next step

The Alpha workflow runs baseline checks, GPUI type checking and the isolated contract on Linux. macOS builds the workspace and runs tests and the demo. The baseline at 8813f9a passed Linux and macOS CI, including the SQLite alias regression. The GPUI dependency proc-macro-error2 emits a future compatibility warning. Confirm the hosted jobs and run Finder, accessibility and sleep tests on a clean Mac before treating this as a Mac alpha.

The first hosted macOS build succeeded but journal startup failed. Linux reproduced the failure with an aliased parent. Resolve the checked directory before SQLite opens the database with NOFOLLOW. The regression test also rejects a link at the database itself.

## Restart a connected batch (R2)

The CLI and desktop share one SQLite queue per endpoint, user and remote root. Start a batch with upload or download. To stop before dispatch, use queue-upload or queue-download. Run queue to inspect saved paths. Use resume with the original local directory or clear-queue to forget remaining selections. A Finder batch spanning folders can resume in the desktop. Clearing a queue never clears an uncertain publication.

The v2 migration preserves pending jobs. Uploads must match the saved SHA-256. Downloads fetch the current server version on dispatch. Completion and removal of the matching queue ID are atomic. On Linux the fixture restarts the CLI between commands, refuses a changed source, resumes only the remaining file, rejects a different download root and rolls back a duplicate batch.

## Desktop review (R2)

Pass one or more groups of PROFILE KEY STATE_DIR LOCAL_DIR arguments. Use private, separate test directories. All configured keys, profiles and state directories are excluded from connected uploads. Set DOCKYARD_EDITOR to the absolute path of a trusted blocking editor. Select a server text file and choose Edit local copy. After closing the editor, review the diff and the .edited destination, then upload a separate copy or keep the draft. The CLI edit command also requires an absolute executable path.

Linux OpenSSH now tests a CLI-to-desktop queue handoff, the desktop model with 24 files and two existing names, a blocking synthetic editor, conflict retention, reviewed bytes after further edits and download. A second daemon with a fresh host key on the same port must fail before authentication.

## Owner review checkpoint

Local Linux checks passed with 11 fast tests, 4 isolated OpenSSH tests and a GPUI test window exercising a pointer drag, keyboard selection and PNG preview. A regression test reproduces a moved profile path and blocks a download into it. Key and state paths are resolved before use. The diff view blocks underlying keyboard actions. Dependency policy passed for bans and sources. CI runs the GPUI test on macOS as well.

Use the [review guide](review.md) for the Finder run. Next, confirm native Finder drops, accessibility and sleep behavior on Mac hardware. No GUI automation result covers those manual checks.

GitHub reported the macos-latest jobs for c3139a3 and ecef0ea as cancelled while queued, without build logs. Linux passed both. Use the standard macos-15-intel pool for the same clean build, test suite, CLI demo and GPUI test. This covers x86_64 only. Recheck Apple silicon separately.

## Apple Silicon Finder build

The branch-only Finder review job builds a standalone arm64 app with static OpenSSL, checks the linked libraries and uses a local ad hoc signature. It extracts the ZIP and runs the packaged executable against the synthetic 24-file batch before attaching it to the Actions run for seven days. This is a review artifact without Developer ID or notarization. No signing credentials are required.

Extract the ZIP on Apple silicon with macOS 13 or later. Launch Dockyard.app to open the demo folder automatically and follow the [Finder steps](review.md#try-finder-on-a-mac) from step 1. The bundle check does not exercise Finder.

## Finder build 2 — missing labels

Build 1 showed controls without text. Its arm64 dependency tree enabled only runtime_shaders. GPUI 0.2.2 uses NoopTextSystem on macOS without font-kit, which supplies placeholder widths and empty glyph bitmaps. Keep font-kit enabled in the macOS dependency itself. The Finder job now checks the build features and compares the default UI font advances for i and W in the extracted executable. This catches the null backend even when the file demo succeeds. Check the visible labels and Finder drop on a Mac.

## Local OpenSSH session

Run `scripts/openssh.sh --local` on macOS to start the connected desktop with one disposable profile. A failed transfer check stops startup. Closing the window ends the session and checks the original and remote photos against a SHA-256 manifest made before the first upload. The automatic variant, `--local-check`, sends the same batch through the desktop model on Linux or macOS. Check the actual drop and window closure in Finder separately.
