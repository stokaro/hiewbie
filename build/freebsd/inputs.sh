# shellcheck shell=bash
# Download, verify and unpack the pinned FreeBSD 14.5 inputs, and set up the
# cross linker. qualify.sh and restart.sh source this file and run from the
# repository root in the FreeBSD builder image (build/freebsd/Dockerfile).

# Set the guest and input names of a FreeBSD target. The callers use them.
# shellcheck disable=SC2034
freebsd_select() {
    case "$1" in
        x86_64-unknown-freebsd)
            guest=amd64
            image_arch=amd64
            base_path=amd64
            base_file=base-amd64.txz
            image=FreeBSD-14.5-RELEASE-amd64-BASIC-CI-ufs.raw.xz
            emulator=qemu-system-x86_64
            ;;
        aarch64-unknown-freebsd)
            guest=arm64
            image_arch=aarch64
            base_path=arm64/aarch64
            base_file=base-aarch64.txz
            image=FreeBSD-14.5-RELEASE-arm64-aarch64-BASIC-CI-ufs.raw.xz
            emulator=qemu-system-aarch64
            ;;
        *) echo "Unsupported FreeBSD release target: $1" >&2; return 2 ;;
    esac
}

# Fetch base.txz and the guest image of the selected target, check them against
# inputs.sha256, and unpack the sysroot to <work>/sysroot and the guest disk to
# <work>/freebsd.raw. HIEWBIE_FREEBSD_DOWNLOADS names a cache directory.
freebsd_inputs() {
    local out=$1 work=$2
    # The canonical download and legacy ftp hosts share FreeBSD's CDN.
    local origins=(https://mirrors.rit.edu/FreeBSD https://ftp.de.freebsd.org/FreeBSD https://download.freebsd.org)
    awk -v base="$base_file" -v image="$image" '$2 == base || $2 == image' \
        build/freebsd/inputs.sha256 > "$out/freebsd-inputs.sha256"
    test "$(wc -l < "$out/freebsd-inputs.sha256")" -eq 2
    mkdir "$work/sysroot"
    local downloads=${HIEWBIE_FREEBSD_DOWNLOADS:-"$work/downloads"}
    mkdir -p "$downloads"
    (
        cd "$downloads" || exit
        fetch() {
            local path=$1 destination=$2 origin
            if [[ -f $destination ]]; then
                printf 'Using cached %s\n' "$destination"
                return
            fi
            for origin in "${origins[@]}"; do
                printf 'Downloading %s from %s\n' "$destination" "$origin"
                if curl --fail --location --silent --show-error \
                    --proto '=https' --proto-redir '=https' \
                    --connect-timeout 15 --max-time 150 --speed-time 45 --speed-limit 65536 \
                    --write-out 'Downloaded %{size_download} bytes in %{time_total}s\n' \
                    "$origin/$path" -o "$destination.partial"; then
                    mv "$destination.partial" "$destination"
                    return
                fi
            done
            rm -f "$destination.partial"
            return 1
        }
        fetch "releases/$base_path/14.5-RELEASE/base.txz" "$base_file"
        fetch "releases/CI-IMAGES/14.5-RELEASE/$image_arch/Latest/$image" "$image"
        sha256sum --strict --check "$out/freebsd-inputs.sha256"
        printf 'Extracting verified %s sysroot and guest image\n' "$guest"
        tar --warning=no-unknown-keyword -xJf "$base_file" -C "$work/sysroot" \
            ./usr/lib ./usr/include ./lib ./libexec
        xz --decompress --stdout "$image" | dd of="$work/freebsd.raw" bs=4M conv=sparse status=none
    ) 2>&1 | tee "$out/inputs.log"
}

# Link and compile C code for <target> against <work>/sysroot.
freebsd_linker() {
    local target=$1 work=$2
    export HIEWBIE_FREEBSD_SYSROOT="$work/sysroot" HIEWBIE_FREEBSD_TARGET="$target"
    cat > "$work/freebsd-clang" <<'LINKER'
#!/bin/sh
exec clang-18 --target="${HIEWBIE_FREEBSD_TARGET}14.5" --sysroot="$HIEWBIE_FREEBSD_SYSROOT" --ld-path=/usr/bin/ld.lld-18 "$@"
LINKER
    chmod 755 "$work/freebsd-clang"
    local target_env=${target//-/_}
    export "CARGO_TARGET_${target_env^^}_LINKER=$work/freebsd-clang"
    export "CC_${target_env}=$work/freebsd-clang"
}
