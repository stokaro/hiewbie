#!/bin/sh
# Run the checked-in example extensions with a release binary and compare what
# they report. The minimum-runtime guests and the native CI jobs use this, so it
# needs only a POSIX shell, on Windows the one of Git. hiewbie validates each
# complete binary HXE; this script reports the SHA-256 of those same artifact bytes.
# Usage: extension-check.sh <hiewbie> <directory with .hxe artifacts> <expected>
set -eu

binary=$1
extensions=$(cd "$2" && pwd)
expected=$(cd "$(dirname "$3")" && pwd)/$(basename "$3")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
# One example keeps private data. Windows has one directory for all of it.
export XDG_STATE_HOME="$work/state" XDG_CONFIG_HOME="$work/config" LOCALAPPDATA="$work/local"
cd "$work"

printf 'MZ\220\000\314\314\314\314\125\213\354 aGVsbG8gd29ybGQgZnJvbSBoaWV3Ymll \314\314\314\314\314\000' >code.bin
printf '48 65 6C 6C 6F' >text.bin
printf '48 65 6D 6C' >other.bin
printf 'frame: 55 8B ??\n' >patterns.txt
# A PNG image that has only the last chunk.
printf '\211PNG\r\n\032\n\000\000\000\000IEND\256\102\140\202' >empty.png
printf '0000000000400078 T start\n                 U exit\n' >symbols.txt
# A static library with two symbols of the member `b.o`.
{
    printf '!<arch>\n%-48s%-10s`\n' / 30
    printf '\000\000\000\002\000\000\000\142\000\000\000\142first_one\000second\000\000'
    printf '%-48s%-10s`\ncode' b.o/ 4
} >library.a
# An archive with the stored file `a`, which contains `hi`.
{
    printf 'PK\003\004\024\000\000\000\000\000\000\000\041\000\254\052\223\330\002\000\000\000\002\000\000\000\001\000\000\000ahi'
    printf 'PK\001\002\024\000\024\000\000\000\000\000\000\000\041\000\254\052\223\330\002\000\000\000\002\000\000\000\001\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000a'
    printf 'PK\005\006\000\000\000\000\001\000\001\000\057\000\000\000\041\000\000\000\000\000'
} >archive.zip
{
    printf MZ
    dd if=/dev/zero bs=62 count=1 2>/dev/null
} >header.bin
# An x86-64 ELF file that maps its 128 bytes at 0x400000. The zero bytes are in the
# formats, because the printf of FreeBSD ends an argument at one.
{
    printf '\177\105\114\106\002\001\001\000\000\000\000\000\000\000\000\000'
    printf '\002\000\076\000\001\000\000\000\170\000\100\000\000\000\000\000'
    printf '\100\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000'
    printf '\000\000\000\000\100\000\070\000\001\000\000\000\000\000\000\000'
    printf '\001\000\000\000\005\000\000\000\000\000\000\000\000\000\000\000'
    printf '\000\000\100\000\000\000\000\000\000\000\100\000\000\000\000\000'
    printf '\200\000\000\000\000\000\000\000\200\000\000\000\000\000\000\000'
    printf '\000\020\000\000\000\000\000\000\314\314\314\314\314\314\314\303'
} >program.elf
# The first fields of a PE file that was linked on 2001-01-01.
{
    printf MZ
    dd if=/dev/zero bs=58 count=1 2>/dev/null
    printf '\100\000\000\000PE\000\000\144\206\000\000\200\310\117\072'
} >linked.bin
# The headers of a PE32+ file up to a wrong checksum.
{
    printf MZ
    dd if=/dev/zero bs=58 count=1 2>/dev/null
    printf '\100\000\000\000PE\000\000\144\206'
    dd if=/dev/zero bs=14 count=1 2>/dev/null
    printf '\360\000\042\000\013\002'
    dd if=/dev/zero bs=62 count=1 2>/dev/null
    printf '\001\000\000\000'
} >checked.bin
# A program of a toy machine behind a header, and the table of its instructions.
printf 'TOY1\020\000\021\012\040\001\041\001\061\002\377\377\120\000' >toy.bin
cat >toy.txt <<'TABLE'
name Toy 16
record 2 big
F000 1000 ldi r{8:4}, {x0:8}
FF00 2000 add r{4:4}, r{0:4}
FFF0 2100 dec r{0:4}
F000 3000 jnz r{8:4}, {@0:8}
FFFF FFFF halt
TABLE
# A CHIP-8 program: CLS, LD I, LD V0, LD V1, DRW, JP and a sprite.
printf '\000\340\242\014\140\014\141\010\320\025\022\012\360\220\220\220\360' >chip8.bin
# A BNK1 cartridge: the header, a fixed bank with vectors, two switchable banks.
{
    printf 'BNK1\002\000\000\000\000\000\000\000\000\000\000\000'
    printf '\251\001\040\000\200\114\005\360\100'
    dd if=/dev/zero bs=4081 count=1 2>/dev/null | LC_ALL=C tr '\000' '\352'
    printf '\010\360\000\360\010\360'
    printf '\242\000\140'
    dd if=/dev/zero bs=4093 count=1 2>/dev/null | LC_ALL=C tr '\000' '\352'
    printf '\240\001\352\140'
    dd if=/dev/zero bs=4092 count=1 2>/dev/null | LC_ALL=C tr '\000' '\352'
} >banked.bin
# An HDF1 file: the header with its checksum, then a payload of 32 bytes.
{
    printf 'HDF1\001\005\200\000DEMO\000\000\000\000\000\000\000\000\000\000\000\000'
    printf '\003\000\000\000\040\000\321\002'
    dd if=/dev/zero bs=32 count=1 2>/dev/null
} >fields.bin
# A PXT1 file: three 1-bit and four 2-bit tiles.
printf 'PXT1\003\004\000\000\074\102\245\201\245\231\102\074\000\146\377\377\176\074\030\000' >tiles.bin
printf '\030\074\176\377\030\030\030\000\063\063\063\063\063\063\063\063\017\017\017\017\017\017\017\017' >>tiles.bin
printf '\074\102\261\241\201\203\106\074\000\074\176\176\176\174\070\000' >>tiles.bin
printf '\377\020\020\377\377\001\001\377\357\357\357\000\376\376\376\000' >>tiles.bin
printf '\125\252\125\252\125\252\125\252\125\252\125\252\125\252\125\252' >>tiles.bin
before=$(cksum ./*.bin program.elf archive.zip library.a empty.png)

run() {
    extension=$1
    shift
    "$binary" --run-extension "$extensions/$extension.hxe" "$@" >>report.txt
    echo >>report.txt
    record_identity "$extension"
}

# A contribution point of an extension that `run` already recorded.
contribute() {
    extension=$1
    shift
    "$binary" --run-extension "$extensions/$extension.hxe" --contribution "$@" >>report.txt
    echo >>report.txt
}

record_identity() {
    extension=$1
    artifact_digest=$(shasum -a 256 "$extensions/$extension.hxe" 2>/dev/null || sha256sum "$extensions/$extension.hxe")
    printf 'Extension %s %s\n' "$extension" "${artifact_digest%% *}" |
        tr -d '\r' >>identities.txt
}

run command-menu code.bin
run int3-runs code.bin
run int3-to-nop --extension-block 4:8 code.bin
run same-bytes --offset 4 code.bin
run entropy-map code.bin
run byte-map header.bin
run base64-text --extension-service "$extensions/base64-decoder.hxe" code.bin
# The decoder has no command of its own. The expected report includes the
# result of its service call and must match before we emit these identities.
record_identity base64-decoder
run dwords-in-range --extension-argument low=8B550000 --extension-argument high=8B55FFFF code.bin
run block-sum --extension-block 4:8 --extension-argument sum=CRC-16 code.bin
run pattern-list --extension-argument patterns=patterns.txt code.bin
run file-diff --extension-argument other=other.bin text.bin
run mz-header header.bin
run copy-as-c --extension-block 4:8 --extension-output block.c code.bin
run hex-to-bytes --extension-block 0:E text.bin
run zip-entries archive.zip
run library-symbols --extension-argument filter=SEC library.a
run png-chunks empty.png
# It shows its link and its file time, and nobody can accept them here.
run pe-time linked.bin
# It proposes a change, and nobody can accept it here.
run pe-checksum --extension-argument action=Correct checked.bin
run section-entropy program.elf
run nm-names --extension-argument list=symbols.txt program.elf
# A fresh headless document has no saved Names.
run names-to-header code.bin
# Nobody allowed a request or a program, so these do nothing outside.
run known-file code.bin
run file-type code.bin
# The listing command of a decoder; Code uses the decoder itself.
run chip8-decoder --extension-block 0:11 chip8.bin
# The usage command and the decoder of an instruction set in a text file.
run opcode-table --extension-argument table=toy.txt --offset 4 toy.bin
contribute opcode-table decoder --extension-argument table=toy.txt --offset 4 toy.bin
# The layout command of an address map; Goto and Code use the map itself.
run banked-map banked.bin
# The fields command of a format view; F8 shows the screens and edits them.
run header-fields fields.bin
# The tiles command of a pixels view; the view draws the tiles and edits them.
run tile-pixels tiles.bin
# The contribution points of the same four modules. The new title is only
# proposed: nobody saved a decision here.
contribute chip8-decoder decoder --base 200 chip8.bin
contribute chip8-decoder decoder:chip8 --cpu chip8-decoder.chip8.schip --offset A --address 20A --count 2 chip8.bin
contribute banked-map address-map --address E005 --offset 2010 banked.bin
contribute banked-map address-map --bank 0:1 --address 8000 banked.bin
contribute header-fields format-view fields.bin
contribute header-fields format-view --extension-key End --extension-key Enter fields.bin
contribute header-fields format-view --extension-key Down --extension-key Down --extension-key Down --extension-key Down --extension-key F3 --extension-key =1234 fields.bin
contribute tile-pixels pixels tiles.bin
cat block.c >>report.txt

diff "$expected" report.txt
test "$(cksum ./*.bin program.elf archive.zip library.a empty.png)" = "$before"
cat identities.txt
echo "HIEWBIE_EXTENSIONS=$(($(wc -l <identities.txt)))"
