#!/bin/sh
# This program runs inside the isolated FreeBSD guest against read-only ISO input.
set -eu

export LANG=C.UTF-8 TERM=xterm-256color

run_in_pty() {
    printf '\nHIEWBIE_%s\n' "$1"
    shift
    # stty inspects the same FreeBSD PTY slave as the editor.
    # shellcheck disable=SC2016
    script -q /dev/null /bin/sh -euc '
        stty rows 25 cols 80
        before=$(stty -g)
        "$@"
        test "$(stty -g)" = "$before"
        printf "\nHIEWBIE_TERM_RESTORED\n"
    ' editor "$binary" --kbd-flush off --mode hex -- "$@"
}

run_device_fixture() (
    work=$(mktemp -d)
    cd "$work"
    trap 'cd /; if [ -n "${md-}" ]; then mdconfig -d -u "${md#md}"; fi; rm -rf -- "$work"' EXIT
    tar -xzf /mnt/release.tar.gz
    set -- "$PWD"/hiewbie-*/hiewbie
    test "$#" -eq 1
    binary=$1
    read -r version digest machine commit </mnt/identity
    test "$(sha256 -q "$binary")" = "$digest"
    test "$(freebsd-version -k)" = 14.5-RELEASE
    test "$(freebsd-version -u)" = 14.5-RELEASE
    printf HIEWBIE >fixture.raw
    truncate -s 1048576 fixture.raw
    cp fixture.raw expected.raw
    printf '\245' | dd of=expected.raw bs=1 conv=notrunc status=none
    printf 'regular file' >regular.bin
    md=$(mdconfig -a -t vnode -S 512 -f "$work/fixture.raw")
    HIEWBIE_FREEBSD_DEVICE_FIXTURE=/dev/$md
    export HIEWBIE_FREEBSD_DEVICE_FIXTURE
    "$binary" --device --dump -- "$HIEWBIE_FREEBSD_DEVICE_FIXTURE" | grep -q '48 49 45 57 42 49 45'
    "$binary" --capabilities --json | grep -q 'FreeBSD GEOM providers'
    /mnt/persistence-tests --ignored --exact freebsd_device::memory_disk_geometry_and_advisory_access
    chmod 444 "$HIEWBIE_FREEBSD_DEVICE_FIXTURE"
    SHELL=/bin/sh su -m nobody -c 'exec /mnt/persistence-tests --ignored --exact freebsd_device::memory_disk_write_denied_before_edit'
    chmod 600 "$HIEWBIE_FREEBSD_DEVICE_FIXTURE"
    printf 'HIEWBIE_GEOM_NODE=%s\n' "$HIEWBIE_FREEBSD_DEVICE_FIXTURE"
    run_in_pty GEOM_CANCEL regular.bin
    "$binary" --device --dump -- "$HIEWBIE_FREEBSD_DEVICE_FIXTURE" | grep -q '48 49 45 57 42 49 45'
    run_in_pty GEOM_WRITE regular.bin
    "$binary" --device --dump -- "$HIEWBIE_FREEBSD_DEVICE_FIXTURE" | grep -q 'A5 49 45 57 42 49 45'
    mdconfig -d -u "${md#md}"
    md=
    cmp fixture.raw expected.raw
)

if [ "${1-}" = prepare ]; then
    run_device_fixture
    work=$(mktemp -d)
    HIEWBIE_FREEBSD_POSIX_FIXTURE=$work/posix-acl
    HIEWBIE_FREEBSD_NFS4_FIXTURE=$work/nfsv4-acl
    mkdir "$HIEWBIE_FREEBSD_POSIX_FIXTURE" "$HIEWBIE_FREEBSD_NFS4_FIXTURE"
    # Exercise each ACL brand on its own UFS2 scratch filesystem.
    mdmfs -S -s 32m -o acls md "$HIEWBIE_FREEBSD_POSIX_FIXTURE"
    mdmfs -S -s 32m -o nfsv4acls md "$HIEWBIE_FREEBSD_NFS4_FIXTURE"
    chown nobody "$work" "$HIEWBIE_FREEBSD_POSIX_FIXTURE" "$HIEWBIE_FREEBSD_NFS4_FIXTURE"
    ownership="$HIEWBIE_FREEBSD_POSIX_FIXTURE/ownership"
    mkdir "$ownership"
    printf original >"$ownership/foreign-owner.bin"
    printf original >"$ownership/foreign-group.bin"
    chown "nobody:$(id -g nobody)" "$ownership"
    chown nobody:wheel "$ownership/foreign-group.bin"
    chmod 666 "$ownership/foreign-owner.bin" "$ownership/foreign-group.bin"
    export HIEWBIE_FREEBSD_POSIX_FIXTURE HIEWBIE_FREEBSD_NFS4_FIXTURE
    # Only system-attribute inspection needs privilege. Run the remaining
    # persistence tests and editor workflows as the ordinary guest user.
    /mnt/persistence-tests --ignored \
        --exact freebsd_metadata::replacement_refuses_unhandled_system_attributes_before_staging
    # A user without system-namespace privilege cannot list system attributes.
    # Record what replacement then does to one the user cannot see.
    hidden=$HIEWBIE_FREEBSD_POSIX_FIXTURE/hidden
    mkdir "$hidden"
    for file in source keep control; do
        printf original >"$hidden/$file.bin"
    done
    setextattr system hiewbie.system-policy opaque "$hidden/source.bin"
    setextattr user hiewbie.visible retained "$hidden/source.bin"
    setextattr system hiewbie.system-policy opaque "$hidden/keep.bin"
    chown -R nobody "$hidden"
    getextattr system hiewbie.system-policy "$hidden/source.bin" >/dev/null
    protected=$(getextattr system hiewbie.system-policy "$hidden/keep.bin")
    visible=$(getextattr user hiewbie.visible "$hidden/source.bin")
    HIEWBIE_FREEBSD_HIDDEN_ATTRIBUTE=$hidden/source.bin SHELL=/bin/sh su -m nobody -c \
        'exec /mnt/persistence-tests --ignored --exact freebsd_metadata::an_unprivileged_save_cannot_see_system_attributes'
    test "$(cat "$hidden/keep.bin")" = original
    test "$(cat "$hidden/separate.bin")" = Original
    test "$(getextattr system hiewbie.system-policy "$hidden/keep.bin")" = "$protected"
    test "$(cat "$hidden/control.bin")" = Original
    test "$(cat "$hidden/source.bin")" = Original
    test "$(getextattr user hiewbie.visible "$hidden/source.bin")" = "$visible"
    if getextattr -q system hiewbie.system-policy "$hidden/source.bin" >/dev/null 2>&1; then
        echo "The unprivileged replacement kept a system attribute it cannot list" >&2
        exit 1
    fi
    printf '%s\n' HIEWBIE_HIDDEN_SYSTEM_ATTRIBUTE=lost HIEWBIE_HIDDEN_COPY=preserved HIEWBIE_VISIBLE_ATTRIBUTE=preserved
    rm -rf -- "$hidden"
    # `su -m` preserves the caller's environment. Give the unprivileged
    # qualification process writable, task-owned configuration roots instead
    # of inheriting root's inaccessible home directory.
    HOME=$work
    XDG_CONFIG_HOME=$work/.config
    XDG_STATE_HOME=$work/.local/state
    export HOME XDG_CONFIG_HOME XDG_STATE_HOME
    SHELL=/bin/sh exec su -m nobody -c "exec /bin/sh /mnt/guest.sh $work"
fi

cd "$1"
test "$(id -u)" -ne 0
test "$HOME" = "$1"
test "$XDG_CONFIG_HOME" = "$1/.config"
test "$XDG_STATE_HOME" = "$1/.local/state"
test -w "$HOME"
test "$(freebsd-version -k)" = 14.5-RELEASE
test "$(freebsd-version -u)" = 14.5-RELEASE
tar -xzf /mnt/release.tar.gz
set -- "$PWD"/hiewbie-*/hiewbie
test "$#" -eq 1
binary=$1
test -x "$binary"
read -r version digest machine commit </mnt/identity
case "$machine:$(uname -m)" in
    x86_64:amd64|aarch64:arm64) ;;
    *) echo "Guest machine does not match the tagged executable" >&2; exit 1 ;;
esac
test "$(sha256 -q "$binary")" = "$digest"
test "$("$binary" --version)" = "hiewbie $version ($commit)"
/bin/sh /mnt/host-inspection/host-inspection.sh "$binary"
"$binary" --help | grep -q -- '--dump'
"$binary" --capabilities --json >capabilities.json
grep -q '"id": "decode.aarch64"' capabilities.json
grep -q '"id": "extensions.hem"' capabilities.json
awk '/"id":/ { hem = /"extensions.hem"/ } hem && /"status": "limited"/ { found = 1 } END { exit !found }' capabilities.json
helper=$(dirname -- "$binary")/hiewbie-hem-portable-host
test -x "$helper"
printf 'portable HEM helper probe' >hem-input.bin
printf 'MZ-unqualified portable HEM probe' >unqualified.hem
if "$binary" --run-hem "$PWD/unqualified.hem" --json hem-input.bin >hem-unqualified.json 2>hem-unqualified.txt; then
    echo "The packaged helper accepted an invalid HEM module" >&2
    exit 1
fi
grep -q 'unqualified.hem during initialization' hem-unqualified.txt
if grep -q 'qualified portable HEM profile' hem-unqualified.txt; then
    echo "The packaged helper still gates admission on qualification" >&2
    exit 1
fi
printf '%s\n' HIEWBIE_PORTABLE_HEM_HELPER_PASSED
/mnt/core-tests --test-threads=2
/mnt/encoding-tests --test-threads=2 --nocapture
/mnt/encoding-consumers-tests --test-threads=2
test -d "$HIEWBIE_FREEBSD_POSIX_FIXTURE"
test -d "$HIEWBIE_FREEBSD_NFS4_FIXTURE"
# Run the same replacement regression on non-soft-updates UFS as a control
# before the full suite exercises the default guest filesystem.
printf '%s\n' 'Persistence control on UFS without soft updates'
TMPDIR="$HIEWBIE_FREEBSD_POSIX_FIXTURE" /mnt/persistence-tests \
    --exact save_preserves_untouched_bytes_across_copy_boundaries
printf '%s\n' 'Persistence suite on the default guest filesystem'
/mnt/persistence-tests --test-threads=2
# An ordinary rename over the source must not count as a change to it, while
# a write or truncation after the final check must.
printf '%s\n' 'Publication watch on the default guest filesystem'
/mnt/publish-tests --test-threads=1
printf '%s\n' 'Publication and recovery faults on the default guest filesystem'
/mnt/editor-tests --test-threads=2 file::
printf '%s\n' 'Archive members on the default guest filesystem'
/mnt/editor-tests --test-threads=2 archive::
# The first text file of the archive, and an archive inside it.
"$binary" --dump /mnt/tools.zip/docs/readme.txt | grep -q 'A text in a fold'
"$binary" --dump /mnt/tools.zip/inner.zip/deep/inner.txt | grep -q 'A text in an arc'
"$binary" --headers /mnt/tools.zip/HELLO.EXE | grep -q 'PE'
"$binary" --capabilities --json | grep -q '"id": "format.archive"'

# Execute AArch64 instructions in the editor's decoder on an x64 host.
printf '\037\040\003\325\300\003\137\326' >arm64.bin
"$binary" --disassemble --raw --arch aarch64 arm64.bin >arm64.txt
grep -qw nop arm64.txt
grep -qw ret arm64.txt

# The same modules run on every other platform.
/bin/sh /mnt/extension-check.sh "$binary" /mnt/extensions /mnt/extension-check.txt

printf '\353\000\303\000' >branches.bin
run_in_pty DECODE branches.bin

printf '\000\001\002\003\020\021\022\023' >edit.bin
printf '\177\001\002\003\020\021\022\023' >expected.bin
chmod 640 edit.bin
run_in_pty EDIT edit.bin
cmp edit-copy.bin expected.bin
cmp edit.bin expected.bin
test "$(stat -f '%Lp:%u' edit.bin)" = "640:$(id -u)"
"$binary" --dump -- edit.bin | grep -q '7F 01 02 03'
before=$(stat -f '%i:%m:%z' edit.bin)
run_in_pty CANCEL edit.bin
cmp edit.bin expected.bin
test "$(stat -f '%i:%m:%z' edit.bin)" = "$before"

offset=4294967312
marker=AFTER-4G-FREEBSD
printf '%s' "$marker" | dd of=sparse.bin bs=1 seek="$offset" status=none
test "$(stat -f %z sparse.bin)" -eq "$((offset + ${#marker}))"
# UFS accounts for indirect blocks as well as the data extent.
blocks=$(stat -f %b sparse.bin)
test "$((blocks * 512))" -lt 1048576
printf 'Sparse logical bytes %s, allocated bytes %s\n' "$(stat -f %z sparse.bin)" "$((blocks * 512))"
"$binary" --dump --offset 0x100000010 -- sparse.bin | grep -q 'AFTER-4G-FREEBSD'
run_in_pty SPARSE sparse.bin
test "$(stat -f %z sparse.bin)" -eq "$((offset + ${#marker}))"

printf '%s\n' "HIEWBIE_RUNTIME_JSON={\"sha256\":\"$digest\",\"machine\":\"$machine\",\"versions\":{\"os\":\"14.5\"},\"features\":[\"FreeBSD ELF ABI\"],\"checks\":[\"startup\",\"version\",\"help\",\"open\",\"navigation\",\"edit\",\"save\",\"reopen\",\"cancel\",\"terminal-cleanup\",\"host-inspection\",\"cross-isa\",\"archive-extract\",\"sparse-4g\",\"file-identity-permissions\",\"core-fixtures\",\"portable-hem-helper\",\"geom-device-selection\",\"geom-device-advisory-access\",\"geom-device-edit-flush-reopen\"],\"verified_capabilities\":[\"decode.aarch64\",\"decode.x86-32\",\"extensions.hem\"]}"
