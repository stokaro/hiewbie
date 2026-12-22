#!/bin/sh
# Regenerate the raw code fixtures. The committed files came from LLVM 23.1;
# another version can give other bytes. Usage: build.sh LLVM_BIN_DIRECTORY
set -eu
bin=$1
cd "$(dirname "$0")"
object=$(mktemp)
trap 'rm -f "$object"' EXIT

build() {
    name=$1
    target=$2
    shift 2
    "$bin/clang" -target "$target" -ffreestanding -fno-builtin -nostdinc \
        -fno-ident "$@" -c sample.c -o "$object"
    "$bin/llvm-objcopy" -O binary -j .text "$object" "$name.bin"
}

build a32-v5 armv5te-none-eabi -marm -Os
build a32-v7 armv7a-none-eabi -marm -O2
build thumb-v6m thumbv6m-none-eabi -Os
build thumb-v7m thumbv7m-none-eabi -O2
build aarch64 aarch64-none-elf -O2
build riscv32-c riscv32-none-elf -march=rv32imac -mabi=ilp32 -Os
build riscv64-c riscv64-none-elf -march=rv64gc -O2
build riscv64 riscv64-none-elf -march=rv64g -O2
build x86-16 i386-none-elf -m16 -Os
build x86-32 i686-none-elf -O2
build x86-64 x86_64-none-elf -O2
build mips mips-none-elf -O2
build powerpc powerpc-none-elf -O2
