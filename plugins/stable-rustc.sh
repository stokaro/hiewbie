#!/bin/sh
# rustc for build.sh, as Cargo's RUSTC_WRAPPER. Cargo puts the absolute path of
# a crate outside the workspace of the plugin into `-C metadata`. The order of
# the functions in the module depends on it, so the bytes of the module would
# depend on the folder of the checkout. The crate names are different, so one
# value for all of them is enough.
set -eu

rustc=$1
shift
for argument do
    shift
    case $argument in
        metadata=*) argument=metadata=hiewbie ;;
    esac
    set -- "$@" "$argument"
done
exec "$rustc" "$@"
