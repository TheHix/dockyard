# Dockyard alpha

The first milestone is a file transfer you can reproduce without a personal server. Later, someone should be able to drag 24 photos from Finder onto a folder on Studio, skip two existing names and see “22 photos uploaded. 2 skipped.” The originals and the two existing files must stay intact.

## Build order

Build 3 retired the offline demo after the connected tests replaced it. See [current instructions](../README.md).

1. Start with a Rust workspace, transfer model, CLI and offline demo. Give each operation a stable identity. Model skipped files, failures and uncertain outcomes separately. Add cargo xtask doctor, demo and check as the workflows become useful. Test collisions and interruptions before adding more views.
2. Exercise the same contracts against isolated Linux OpenSSH and an SFTP-only account. Bind test ports to loopback, use temporary host and client keys, and verify host identity. Cover refusal to write, identity change, interrupted uploads and retries. Use cargo-deny for dependency policy and include a clean macOS build in CI.
3. Build the first connected path. Support a profile, explicit host and port, agent, key and password where supported. Verify host identity before credentials. Block unexpected changes. Save secrets only by consent in Keychain. Report unsupported jump-host directives and stop before connecting. Do not run shell commands when browsing imported profiles.
4. Copy in both directions. Use bounded queues, cancellation and staging beside the target. Default to keeping existing files. Never escalate permissions or follow untrusted links outside the chosen root. After a lost rename reply reconcile before retrying. Persist progress in SQLite with versioned migrations and a single owner per job across CLI and GUI.
5. Prototype GPUI on macOS. Check Finder drops, keyboard navigation and VoiceOver early. Use the same application scenarios in CLI and GUI. Keep the default server view simple, with an optional local pane. Use independent list or grid layouts. The light Premium Minimal design uses a translucent sidebar, pale surfaces, blue selection, crisp system type and a compact transfer bar. Honor reduced motion and transparency. Group notifications by batch. Use semantic theme roles and an en-US catalog, with no inactive theme or language selector.
6. Open a private local copy in a chosen editor. Show a diff before upload and verify the remote version again. Keep the local edit on conflict. Offer a separate copy when replacement could lose permissions or metadata. Document remaining races. Test sleep, restart and interrupted operations on a Mac before claiming support.

Use English docs and explain architectural decisions as they arise. Record how to reproduce each working slice. Defer the terminal, MCP, GitHub integration, additional themes and translations until the transfer workflow is reliable. No built-in AI subscriptions, real VPS access, privileged remote operations or releases in this milestone.
