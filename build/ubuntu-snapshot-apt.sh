#!/bin/sh
# Pin the signed release metadata. Mirrors may supply the indexes and packages.
# `ubuntu-snapshot-apt install PACKAGE...` then installs from those sources.
set -eu

if [ "${1-}" = install ]; then
    shift
    # A transfer that stalls mid-file does not trip APT's timeout and once
    # held an image build until the job limit. Bound each download pass; the
    # next pass resumes partial files. A slow mirror needed 6 minutes for all.
    pass=1
    until timeout 300 apt-get install -y --download-only --no-install-recommends \
            -o Acquire::Retries=8 -o Acquire::https::Timeout=30 "$@"; do
        if [ "$pass" -ge 3 ]; then
            echo "Package download failed after $pass passes" >&2
            exit 1
        fi
        echo "Package download pass $pass failed or stalled; resuming" >&2
        pass=$((pass + 1))
    done
    DEBIAN_FRONTEND=noninteractive exec apt-get install -y --no-install-recommends "$@"
fi

snapshot=https://snapshot.ubuntu.com/ubuntu/20261129T100000Z
mit=https://mirrors.mit.edu/ubuntu
archive=https://archive.ubuntu.com/ubuntu
keyring=/usr/share/keyrings/ubuntu-archive-keyring.gpg
metadata=/var/lib/hiewbie-ubuntu-snapshot
mirror_list=/etc/apt/hiewbie-ubuntu-mirrors.list
sources=/etc/apt/sources.list.d/hiewbie.list

verify_release() {
    suite=$1
    digest=$2
    release="$metadata/dists/$suite/InRelease"
    printf '%s  %s\n' "$digest" "$release" | sha256sum --strict --check
    gpgv --keyring "$keyring" "$release"
}

verify_release noble cdb2f31d809f589719a53c6ad15f255b27569c4059542ada282aaa21b8e164b0
verify_release noble-updates 2c6fb8179bb7aca0db04f6617076befca38e3641e29f7d1eaebec7483869d30e

# The local mirror supplies the pinned InRelease files and volatile indexes.
# APT verifies indexes by hash and checks packages against the verified indexes.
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

# The base image prefers gzip indexes. Use the pinned xz copies first.
apt-get -c /dev/stdin update -o APT::Update::Error-Mode=any -o Acquire::Retries=2 \
    -o Acquire::https::Timeout=30 -o Acquire::Languages=none \
    -o APT::IndexTargets::deb::CNF::DefaultEnabled=false <<'APT'
#clear Acquire::CompressionTypes::Order;
Acquire::CompressionTypes::Order { "xz"; "gz"; };
APT
for suite in noble noble-updates; do
    cmp "$metadata/dists/$suite/InRelease" \
        "/var/lib/apt/lists/_etc_apt_hiewbie-ubuntu-mirrors.list_dists_${suite}_InRelease"
done
