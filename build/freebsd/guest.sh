#!/bin/sh
# This program runs inside the isolated FreeBSD guest against read-only ISO input.
set -eu

export LANG=C.UTF-8 TERM=xterm-256color
if [ "${1-}" = prepare ]; then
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
read -r version digest machine </mnt/identity
case "$machine:$(uname -m)" in
    x86_64:amd64|aarch64:arm64) ;;
    *) echo "Guest machine does not match the tagged executable" >&2; exit 1 ;;
esac
test "$(sha256 -q "$binary")" = "$digest"
test "$("$binary" --version)" = "hiewbie $version"
"$binary" --help | grep -q -- '--dump'
"$binary" --capabilities --json | grep -q '"id": "decode.aarch64"'
/mnt/core-tests --test-threads=2
test -d "$HIEWBIE_FREEBSD_POSIX_FIXTURE"
test -d "$HIEWBIE_FREEBSD_NFS4_FIXTURE"
# Run the same replacement regression on non-soft-updates UFS as a control
# before the full suite exercises the default guest filesystem.
printf '%s\n' 'Persistence control on UFS without soft updates'
TMPDIR="$HIEWBIE_FREEBSD_POSIX_FIXTURE" /mnt/persistence-tests \
    --exact save_preserves_untouched_bytes_across_copy_boundaries
printf '%s\n' 'Persistence suite on the default guest filesystem'
/mnt/persistence-tests --test-threads=2

# Execute AArch64 instructions in the editor's decoder on an x64 host.
printf '\037\040\003\325\300\003\137\326' >arm64.bin
"$binary" --disassemble --raw --arch aarch64 arm64.bin >arm64.txt
grep -qw nop arm64.txt
grep -qw ret arm64.txt

run_in_pty() {
    printf '\nHIEWBIE_%s\n' "$1"
    shift
    # stty runs on the same FreeBSD PTY slave as the editor.
    # The nested shell expands its own positional arguments and stty state.
    # shellcheck disable=SC2016
    script -q /dev/null /bin/sh -euc '
        stty rows 25 cols 80
        before=$(stty -g)
        "$@"
        test "$(stty -g)" = "$before"
        printf "\nHIEWBIE_TERM_RESTORED\n"
    ' editor "$binary" --mode hex -- "$@"
}

printf '\353\000\303\000' >branches.bin
run_in_pty DECODE branches.bin

printf '\000\001\002\003\020\021\022\023' >edit.bin
printf '\177\001\002\003\020\021\022\023' >expected.bin
chmod 640 edit.bin
run_in_pty EDIT edit.bin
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

printf '%s\n' "HIEWBIE_RUNTIME_JSON={\"sha256\":\"$digest\",\"machine\":\"$machine\",\"versions\":{\"os\":\"14.5\"},\"features\":[\"FreeBSD ELF ABI\"],\"checks\":[\"startup\",\"version\",\"help\",\"open\",\"navigation\",\"edit\",\"save\",\"reopen\",\"cancel\",\"terminal-cleanup\",\"cross-isa\",\"archive-extract\",\"sparse-4g\",\"file-identity-permissions\",\"core-fixtures\"],\"verified_capabilities\":[\"decode.aarch64\",\"decode.x86-32\"]}"
