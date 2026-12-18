#!/bin/sh
# Guest side of build/freebsd/run_restart.py. Runs as root from the read-only
# media with: <phase> <boundary> <ufs|zfs> <publication> <window-seconds>
# <disk|ufsid>.
# The host cuts power after the prepare and verify phases and boots the same
# second disk again; the check phase reports what recovery left behind.
set -u

phase=$1
boundary=$2
filesystem=$3
publication=$4
window=$5
mount_path=$6
disk=/dev/vtbd1

fail() {
    printf '\nHIEWBIE_RESTART_FAILED=%s\n' "$1"
    exit 1
}

# The host checks that no periodic flush could run before each cut.
report_time() {
    echo "HIEWBIE_RESTART_UPTIME $1=$(date +%s.%N)"
}

# Read the test program before mounting, so that loading it later is quick.
cat /media/hiewbie-tests > /dev/null || fail media

case "$filesystem" in
    ufs)
        # The syncer writes a changed file, directory or metadata block after
        # these delays. Each cut must come sooner.
        for delay in filedelay dirdelay metadelay; do
            [ "$(sysctl -n "kern.$delay")" -gt "$window" ] || fail "kern.$delay"
            echo "HIEWBIE_RESTART_SYSCTL kern.$delay=$(sysctl -n "kern.$delay")"
        done
        if [ "$phase" = prepare ]; then
            # Soft updates with journaling, as the FreeBSD installer creates UFS.
            newfs -U -j "$disk" > /dev/null || fail newfs
        else
            if [ "$mount_path" = ufsid ]; then
                # The ufsid label is another devfs node for the same disk, so
                # the filesystem gets another device number, as when a boot
                # finds the disks in another order.
                label=$(glabel status -s | awk -v disk="${disk#/dev/}" \
                    '$1 ~ /^ufsid\// && $3 == disk { print $1 }')
                [ -n "$label" ] || fail ufsid
                disk=/dev/$label
            fi
            # A boot after power loss checks UFS before mounting it, as
            # rc.d/fsck does. With journaled soft updates fsck replays the
            # journal.
            fsck_ffs -p "$disk" || fail fsck
        fi
        mount -t ufs "$disk" /mnt || fail mount
        ;;
    zfs)
        kldload -n zfs || fail kldload
        # The default 5 second transaction group interval would write
        # unsynced changes during a case. Each cut must come sooner than this.
        sysctl "vfs.zfs.txg.timeout=$window" > /dev/null || fail txg
        echo "HIEWBIE_RESTART_SYSCTL vfs.zfs.txg.timeout=$(sysctl -n vfs.zfs.txg.timeout)"
        if [ "$phase" = prepare ]; then
            zpool create -m /mnt hiewbie "$disk" || fail zpool
        else
            # Importing the pool replays its intent log. The host gives every
            # boot the same host ID, so this is the same host's pool.
            zpool import hiewbie || fail import
        fi
        ;;
    *) fail filesystem ;;
esac
echo "HIEWBIE_RESTART_MOUNT $(mount | grep ' on /mnt ')"
echo "HIEWBIE_RESTART_KERNEL $(uname -r)"
# Recovery records name files by device and inode number.
echo "HIEWBIE_RESTART_DEVICE $(stat -f %d /mnt)"
if [ "$phase" != prepare ]; then
    # Show what the cut left before recovery changes it.
    ls -lai /mnt/case /mnt/case/.hiewbie-reserve-* 2> /dev/null
    cat /mnt/case/.hiewbie-recovery-* 2> /dev/null
    echo
fi
report_time mounted

export HIEWBIE_TEST_RESTART_DIRECTORY=/mnt/case
export HIEWBIE_TEST_RESTART_BOUNDARY="$boundary"
export HIEWBIE_TEST_RESTART_PHASE="$phase"
export HIEWBIE_TEST_RESTART_PUBLICATION="$publication"
run() {
    /media/hiewbie-tests --exact file::recovery::tests::restart_durability_case \
        --nocapture --test-threads=1
}
case "$phase" in
    prepare)
        run &
        waited=0
        while [ ! -e /mnt/case/ready ]; do
            waited=$((waited + 1))
            [ "$waited" -le 1200 ] || fail ready
            sleep 0.1
        done
        report_time cut
        echo HIEWBIE_RESTART_READY
        ;;
    verify | check)
        # Verify moves a reserved original back, copies and clears the
        # record. The host cuts power again after this, so no result may
        # depend on a later sync.
        run
        status=$?
        report_time cut
        echo "HIEWBIE_RESTART_EXIT=$status"
        ;;
    *) fail phase ;;
esac
# The host cuts power now.
sleep 600
fail kill
