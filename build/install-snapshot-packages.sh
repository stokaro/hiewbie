#!/bin/sh
# Keep APT's signed indexes and exact solver plan. Alternate origins supply
# only package bytes, which must match the signed snapshot record.
set -eu

export LC_ALL=C
export PATH="$PATH:/usr/lib/apt"

fetch_archive() {
    cache=$1
    snapshot=$2
    uri=$3
    archive=$4
    size=$5
    digest=$6
    partial="$cache/partial/$archive"
    log="$partial.log"
    snapshot_root="https://snapshot.ubuntu.com/ubuntu/$snapshot/"
    case "$uri" in
        "$snapshot_root"pool/*)
            pool_path=${uri#"$snapshot_root"}
            set -- "https://archive.ubuntu.com/ubuntu/$pool_path" \
                "https://mirrors.mit.edu/ubuntu/$pool_path" "$uri"
            ;;
        *) set -- "$uri" ;;
    esac
    for origin do
        rm -f -- "$partial"
        if timeout 120s apt-helper -o Acquire::Retries=0 \
                -o Acquire::https::Timeout=15 download-file "$origin" "$partial" "$digest" \
                > "$log" 2>&1 \
            && [ "$(stat -c %s -- "$partial")" = "$size" ] \
            && printf '%s  %s\n' "${digest#SHA256:}" "$partial" | sha256sum --check --status; then
            mv -- "$partial" "$cache/$archive"
            printf 'Verified %s from %s\n' "$archive" "${origin%%/pool/*}"
            return
        fi
        printf >&2 'Package %s unavailable or failed verification at %s\n' "$archive" "${origin%%/pool/*}"
    done
    cat >&2 "$log"
    exit 1
}

if [ "${1-}" = --fetch ]; then
    shift
    fetch_archive "$@"
    exit
fi

snapshot=$1
shift
cache=$(mktemp -d)
trap 'rm -rf -- "$cache"' EXIT
chmod 755 "$cache"
install -d -m 700 -o _apt "$cache/partial"

# APT 2.8 defaults to MD5 in --print-uris unless ForceHash is supplied.
apt-get -o "Dir::Cache::archives=$cache" -o Acquire::ForceHash=SHA256 \
    --print-uris --yes --no-install-recommends install "$@" > "$cache/plan"
awk -v snapshot="https://snapshot.ubuntu.com/ubuntu/$snapshot/pool/" '
    BEGIN { quote = sprintf("%c", 39) }
    substr($0, 1, 1) == quote {
        uri = substr($1, 2, length($1) - 2)
        if (NF != 4 || substr($1, length($1)) != quote ||
            (index(uri, snapshot) != 1 && index(uri, "https://ports.ubuntu.com/ubuntu-ports/pool/") != 1) ||
            uri !~ /^https:\/\/[[:alnum:].:/_%+~-]+$/ ||
            uri ~ /\/\.\.?\// ||
            $2 !~ /^[[:alnum:]][[:alnum:]._%+~-]*\.deb$/ || seen[$2]++ ||
            $3 !~ /^[0-9]+$/ || $4 !~ /^SHA256:[[:xdigit:]]+$/ || length($4) != 71) {
            print "Invalid package download record: " $0 > "/dev/stderr"
            exit 1
        }
        print uri, $2, $3, $4
    }
' "$cache/plan" > "$cache/downloads"
xargs -r -n 4 -P 6 "$0" --fetch "$cache" "$snapshot" < "$cache/downloads"

# The cache is private to this invocation. Only verified archives reached it.
DEBIAN_FRONTEND=noninteractive apt-get -o "Dir::Cache::archives=$cache" \
    --no-download --yes --no-install-recommends install "$@"
