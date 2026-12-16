#!/usr/bin/env bash
set -euo pipefail
umask 077
mkdir -p target
root=$(mktemp -d "$PWD/target/fixture.XXXXXXXX")
pid=
cleanup() {
 if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
 chmod 700 "$root/remote" || true
 rm -rf -- "$root"
}
trap cleanup EXIT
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
StrictModes $(if [[ $(stat -c %u /) == 65534 ]]; then echo no; else echo yes; fi)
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
