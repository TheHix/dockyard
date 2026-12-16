#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
mode=${1:-contract}
case "$mode" in
  contract|--local-check|--ui-check) ;;
  --local) [[ $(uname -s) == Darwin ]] || { echo "Use --local-check on Linux." >&2; exit 1; } ;;
  *) echo "Usage: scripts/openssh.sh [--local|--local-check|--ui-check]" >&2; exit 1 ;;
esac
[[ $EUID != 0 && -x /usr/sbin/sshd ]] || { echo "Run as a regular user with OpenSSH server installed." >&2; exit 1; }
unset SSH_AUTH_SOCK SSH_AGENT_PID
strict=yes
if [[ $(uname -s) == Darwin ]]; then
  # Keep disposable credentials outside Documents and iCloud Drive.
  base=$(cd "${TMPDIR:?}" && pwd -P)
else
  mkdir -p target
  base=$(cd target && pwd -P)
  if [[ $(stat -c %u /) == 65534 ]]; then strict=no; fi
fi
[[ "$base" =~ ^/[a-zA-Z0-9_./-]+$ ]] || { echo "Use a fixture path without spaces or special characters." >&2; exit 1; }
if [[ "$mode" != contract ]]; then
  export CARGO_TARGET_DIR="$PWD/target"
  build=(--locked -p dockyard-desktop)
  if [[ $(uname -s) == Darwin ]]; then build+=(--features finder-review); fi
  cargo test "${build[@]}" --lib --no-run
  if [[ "$mode" == --local ]]; then cargo build "${build[@]}"; fi
fi
root=$(mktemp -d "$base/fixture.XXXXXXXX")
pid=
cleanup() {
 if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
 chmod 700 "$root/remote" || true
 if [[ -d "$root/Mac" ]]; then chmod 700 "$root/Mac"; fi
 rm -rf -- "$root"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
mkdir "$root/remote"
for key in host replacement client; do
 ssh-keygen -q -t ed25519 -N '' -f "$root/$key"
done
port=$(python3 -c 'import socket
with socket.socket() as s:
 s.bind(("127.0.0.1",0))
 print(s.getsockname()[1])')
cat > "$root/config" <<CONFIG
Port $port
ListenAddress 127.0.0.1
HostKey $root/host
PidFile $root/pid
# The sandbox can map the filesystem root to nobody. Only this private fixture supplies keys.
StrictModes $strict
AuthorizedKeysFile $root/client.pub
AllowUsers $(id -un)
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
DisableForwarding yes
PermitTTY no
PermitUserRC no
Subsystem sftp internal-sftp
ForceCommand internal-sftp -d $root/remote
CONFIG
start_fixture() {
/usr/sbin/sshd -D -e -f "$root/config" 2>"$root/log" &
pid=$!
for i in {1..100}; do
 if ! kill -0 "$pid"; then cat "$root/log"; exit 1; fi
 if [[ -s "$root/pid" ]]; then break; fi
 sleep 0.05
done
test -s "$root/pid"
}
start_fixture
cat > "$root/profile" <<CONFIG
HostName 127.0.0.1
Port $port
User $(id -un)
Fingerprint $(ssh-keygen -lf "$root/host.pub" -E sha256 | awk '{print $2}')
CONFIG
if [[ "$mode" != contract ]]; then
  mv "$root/profile" "$root/Loopback"
  unset DOCKYARD_INTERACTIVE
  if [[ "$mode" != --local-check ]]; then export DOCKYARD_INTERACTIVE=1; fi
  DOCKYARD_FIXTURE="$root" cargo test "${build[@]}" --lib -- --ignored --exact model::tests::local_sftp || { cat "$root/log" >&2; exit 1; }
  # A misspelled test filter can exit successfully with zero tests.
  cmp "$root/received/photo-02.png" "$root/seed/photo-02.png"
  echo "SFTP verified on 127.0.0.1. Upload, skip and download checks passed."
  if [[ -n "${DOCKYARD_BUNDLE:-}" ]]; then
    "$DOCKYARD_BUNDLE" --verify-bundle "$root/Loopback" "$root/client" "$root/state" "$root/Mac" | grep -Fx "SFTP listing verified. Remote files: 24"
  fi
  if [[ "$mode" == --ui-check ]]; then
    unset DOCKYARD_INTERACTIVE
    DOCKYARD_FIXTURE="$root" cargo test "${build[@]}" --features ui-tests --bin dockyard-desktop -- --include-ignored --skip restore_and_navigate
    DOCKYARD_FIXTURE="$root" cargo test "${build[@]}" --features ui-tests --bin dockyard-desktop -- --ignored --exact ui::tests::restore_and_navigate
    for leaf in Album/sub/new Backup/deep/copy; do
      cmp "$root/Mac/Local folder/Nested/$leaf" "$root/remote/Server folder/Inner/$leaf"
    done
    cmp "$root/Mac/Local folder/Nested/note.txt" "$root/remote/Server folder/Inner/note.txt"
    cmp "$root/Mac/photo-03.png" "$root/remote/photo-03.png"
    exit 0
  fi
  if [[ "$mode" == --local ]]; then
    chmod 400 "$root/Mac"/*.png
    chmod 500 "$root/Mac"
    echo "Drop the 24 test photos on Loopback. Closing Dockyard deletes both temporary folders."
    /usr/bin/open "$root/Mac"
    "$CARGO_TARGET_DIR/debug/dockyard-desktop" "$root/Loopback" "$root/client" "$root/state" "$root/Mac"
  fi
  (cd "$root" && shasum -a 256 -c expected.sha256) >"$root/verification" || {
    echo "Incomplete transfer or changed files. Check the batch before closing Dockyard next time." >&2
    exit 1
  }
  echo "Verified all 24 originals and 24 server files."
  exit 0
fi
DOCKYARD_FIXTURE="$root" cargo test --locked -p dockyard-sftp --test openssh -- --ignored --test-threads=1 || { cat "$root/log"; exit 1; }
mkdir "$root/state" "$root/out"
printf 'sample' > "$root/cli.txt"
cli() {
 cargo run --locked --quiet -p dockyard -- "$1" "$root/profile" "$root/client" "$root/state" "$2" cli.txt
}
cli upload "$root"
cli upload "$root" | grep -F 'Skipped'
cli download "$root/out"
cmp "$root/cli.txt" "$root/out/cli.txt"
printf 'original' > "$root/out/cli.txt"
cli download "$root/out" | grep -F 'Skipped'
test "$(cat "$root/out/cli.txt")" = original
# Model a crash after a successful rename but before the final journal update.
python3 - "$root/state/jobs.sqlite3" <<'PY'
import sqlite3,sys
with sqlite3.connect(sys.argv[1]) as db:
    assert db.execute("UPDATE jobs SET phase='pending' WHERE id=1 AND phase='completed'").rowcount == 1
PY
if cli upload "$root"; then exit 1; fi
cli review-upload "$root"
if cargo run --locked --quiet -p dockyard -- upload "$root/profile" "$root/client" "$root/state" "$root" client; then exit 1; fi
test ! -e "$root/remote/client"
# An isolated, short-lived agent with only the generated identity.
ssh-agent -a "$root/socket" bash -ec '
  ssh-add -q "$1/client"
  cargo run --locked --quiet -p dockyard -- list "$1/profile" agent "$1/state" "$1/out" >/dev/null
' fixture "$root"
batch() {
 cargo run --locked --quiet -p dockyard -- "$1" "$root/profile" "$root/client" "$root/state" "$root/out" "${@:2}"
}
printf 'first' > "$root/out/one"
printf 'second' > "$root/out/two"
batch queue-upload one two
test ! -e "$root/remote/one"
batch queue | grep 'Upload .*one Queued'
printf 'changed' > "$root/out/two"
if batch resume; then exit 1; fi
cmp "$root/out/one" "$root/remote/one"
test ! -e "$root/remote/two"
batch queue | grep 'Upload .*two Queued'
printf 'second' > "$root/out/two"
batch resume
cmp "$root/out/two" "$root/remote/two"
test -z "$(batch queue)"
batch queue-download cli.txt
if cargo run --locked --quiet -p dockyard -- resume "$root/profile" "$root/client" "$root/state" "$root"; then exit 1; fi
batch queue | grep 'Download .*cli.txt Queued'
batch resume | grep 'Skipped'
test "$(cat "$root/out/cli.txt")" = original
if batch queue-upload one one; then exit 1; fi
test -z "$(batch queue)"
printf 'from CLI' > "$root/out/handoff.txt"
batch queue-upload handoff.txt
DOCKYARD_FIXTURE="$root" cargo test --locked -p dockyard-desktop --test connected -- --ignored
test -z "$(batch queue)"
printf 'yes\n' | cargo run --locked --quiet -p dockyard -- edit "$root/profile" "$root/client" "$root/state" "$root/out" cli.txt cli-edited.txt "$root/editor"
test "$(cat "$root/remote/cli-edited.txt")" = approved
test "$(cat "$root/remote/cli.txt")" = sample
# Replace the fixture's host key at the same endpoint without changing the client pin.
kill "$pid"
wait "$pid" || true
pid=
sed -i 's|/host$|/replacement|' "$root/config"
start_fixture
if batch list >"$root/rotation" 2>&1; then exit 1; fi
grep -F 'E_HOST_KEY' "$root/rotation"
