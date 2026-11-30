#!/bin/sh
# Pin the signed release metadata. Mirrors may supply the indexes and packages.
set -eu

snapshot=https://snapshot.ubuntu.com/ubuntu/20261129T100000Z
mit=https://mirrors.mit.edu/ubuntu
archive=https://archive.ubuntu.com/ubuntu
keyring=/usr/share/keyrings/ubuntu-archive-keyring.gpg
metadata=/var/lib/hiewbie-ubuntu-snapshot
mirror_list=/etc/apt/hiewbie-ubuntu-mirrors.list
sources=/etc/apt/sources.list.d/hiewbie.list
download=$(mktemp -d)
trap 'rm -rf -- "$download"' EXIT
chown _apt "$download"

fetch_release() {
    suite=$1
    digest=$2
    release="$metadata/dists/$suite/InRelease"
    install -d "$(dirname "$release")"
    for origin in "$snapshot" "$mit" "$archive"; do
        rm -f "$download/InRelease"
        if /usr/lib/apt/apt-helper -o Acquire::Retries=1 \
                -o Acquire::https::Timeout=15 download-file \
                "$origin/dists/$suite/InRelease" "$download/InRelease" "SHA256:$digest" \
            && gpgv --keyring "$keyring" "$download/InRelease"; then
            install -m 0644 "$download/InRelease" "$release"
            return
        fi
    done
    printf >&2 'Unable to verify the pinned InRelease for %s\n' "$suite"
    exit 1
}

fetch_release noble cdb2f31d809f589719a53c6ad15f255b27569c4059542ada282aaa21b8e164b0
fetch_release noble-updates 2c6fb8179bb7aca0db04f6617076befca38e3641e29f7d1eaebec7483869d30e

# The local mirror supplies the pinned InRelease files. APT verifies indexes
# fetched by hash and checks package archives against those verified indexes.
printf '%s\t%s\n' \
    "file:$metadata/" 'priority:1 type:index' \
    "$mit/" 'priority:2' \
    "$archive/" 'priority:3' \
    "$snapshot/" 'priority:4' > "$mirror_list"
rm /etc/apt/sources.list.d/ubuntu.sources
for suite in noble noble-updates; do
    printf 'deb [arch=amd64 by-hash=force check-valid-until=no signed-by=%s] mirror+file:%s %s main universe\n' \
        "$keyring" "$mirror_list" "$suite"
done > "$sources"
case ${1-} in
    '') ;;
    riscv64)
        dpkg --add-architecture riscv64
        printf 'deb [arch=riscv64 signed-by=%s] https://ports.ubuntu.com/ubuntu-ports/ noble main universe\n' \
            "$keyring" >> "$sources"
        ;;
    *) exit 2 ;;
esac

apt-get update -o APT::Update::Error-Mode=any -o Acquire::Retries=2 \
    -o Acquire::https::Timeout=30 -o Acquire::Languages=none \
    -o APT::IndexTargets::deb::CNF::DefaultEnabled=false
for suite in noble noble-updates; do
    cmp "$metadata/dists/$suite/InRelease" \
        "/var/lib/apt/lists/_etc_apt_hiewbie-ubuntu-mirrors.list_dists_${suite}_InRelease"
done
