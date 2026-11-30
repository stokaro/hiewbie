#!/bin/sh
# Run in a disposable Ubuntu container. APT commands are replaced by fixtures.
set -eu
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
mkdir "$root/bin"
export APT_TEST_ROOT=$root
export PATH="$root/bin:$PATH"
installer=$(dirname "$0")/install-snapshot-packages.sh

snapshot=20261129T100000Z
snapshot_uri="https://snapshot.ubuntu.com/ubuntu/$snapshot/pool/main/t/test/test_1_amd64.deb"
ports_uri=https://ports.ubuntu.com/ubuntu-ports/pool/main/t/test/test_1_riscv64.deb
archive=test_1_amd64.deb
digest=SHA256:$(printf good | sha256sum | cut -d ' ' -f 1)

cat > "$root/bin/apt-get" <<'MOCK'
#!/bin/sh
set -eu
cache=
phase=
force_hash=
for arg do
    case "$arg" in
        Dir::Cache::archives=*) cache=${arg#*=} ;;
        Acquire::ForceHash=SHA256) force_hash=yes ;;
        --print-uris) phase=plan ;;
        --no-download) phase=install ;;
    esac
done
[ -n "$cache" ]
case "$phase" in
    plan)
        [ "$force_hash" = yes ]
        printf 'Reading package lists...\n'
        cat "$APT_TEST_ROOT/plan"
        ;;
    install)
        [ "$(cat "$cache/test_1_amd64.deb")" = good ]
        if [ "$APT_TEST_MODE" = mirror ]; then
            [ "$(cat "$cache/test_1_riscv64.deb")" = good ]
        fi
        [ "$arg" = 'test=1' ]
        touch "$APT_TEST_ROOT/installed"
        ;;
    *) exit 1 ;;
esac
MOCK
cat > "$root/bin/apt-helper" <<'MOCK'
#!/bin/sh
set -eu
[ "$5" = download-file ]
printf '%s\n' "$6" >> "$APT_TEST_ROOT/attempts"
case "$APT_TEST_MODE/$6" in
    */https://archive.ubuntu.com/*) printf evil > "$7" ;;
    mirror/https://mirrors.mit.edu/* | mirror/https://ports.ubuntu.com/*) printf good > "$7" ;;
    snapshot/https://snapshot.ubuntu.com/*) printf good > "$7" ;;
    *) exit 1 ;;
esac
MOCK
chmod +x "$root/bin/apt-get" "$root/bin/apt-helper"

record() {
    printf "'%s' %s 4 %s\n" "$1" "$2" "$3"
}

export APT_TEST_MODE=mirror
{
    record "$snapshot_uri" "$archive" "$digest"
    record "$ports_uri" test_1_riscv64.deb "$digest"
} > "$root/plan"
"$installer" "$snapshot" test=1
test -f "$root/installed"
grep -Fxq "https://archive.ubuntu.com/ubuntu/pool/main/t/test/$archive" "$root/attempts"
grep -Fxq "https://mirrors.mit.edu/ubuntu/pool/main/t/test/$archive" "$root/attempts"
grep -Fxq "$ports_uri" "$root/attempts"
test "$(wc -l < "$root/attempts" | tr -d ' ')" = 3

rm "$root/installed"
: > "$root/attempts"
export APT_TEST_MODE=snapshot
record "$snapshot_uri" "$archive" "$digest" > "$root/plan"
"$installer" "$snapshot" test=1
test -f "$root/installed"
test "$(tail -1 "$root/attempts")" = "$snapshot_uri"

rm "$root/installed"
: > "$root/attempts"
export APT_TEST_MODE=invalid
if "$installer" "$snapshot" test=1; then
    echo >&2 'Unverified package was accepted.'
    exit 1
fi
test ! -e "$root/installed"

: > "$root/attempts"
record "$snapshot_uri" "$archive" MD5Sum:00000000000000000000000000000000 > "$root/plan"
if "$installer" "$snapshot" test=1; then
    echo >&2 'Invalid download plan was accepted.'
    exit 1
fi
test ! -s "$root/attempts"

echo 'Pinned Ubuntu package fallback tests passed.'
