/* Test-only faults for the editor process launched by pty_lifecycle_faults.py. */
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE /* RTLD_NEXT in dlfcn.h */
#endif

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

#ifdef __APPLE__
#define ORIGINAL(name) name
#define HOOK(result, name, arguments) static result fault_##name arguments
#define INTERPOSE(name)                                                        \
    __attribute__((used, section("__DATA,__interpose"))) static const struct {   \
        const void *replacement;                                               \
        const void *original;                                                  \
    } name##_interposition = {(const void *)&fault_##name, (const void *)&name}
#else
#include <dlfcn.h>
#define ORIGINAL(name) ((__typeof__(&name))dlsym(RTLD_NEXT, #name))
#define HOOK(result, name, arguments) result name arguments
#endif

/* While .slow-read exists, delay each read of the viewed file and append one
 * byte to the marker, so the supervisor can count reads per terminal event. */
static void slow_fixture_read(int fd) {
    struct stat opened, named;
    if (fd == STDIN_FILENO || access(".slow-read", F_OK) != 0) return;
    if (fstat(fd, &opened) != 0 || stat("lifecycle.bin", &named) != 0) return;
    if (opened.st_dev != named.st_dev || opened.st_ino != named.st_ino) return;
    int log = open(".slow-read", O_WRONLY | O_APPEND);
    if (log != -1) {
        (void)ORIGINAL(write)(log, "r", 1);
        close(log);
    }
    nanosleep(&(struct timespec){.tv_nsec = 100000000}, NULL);
}

HOOK(ssize_t, read, (int fd, void *buffer, size_t size)) {
    slow_fixture_read(fd);
    ssize_t result = ORIGINAL(read)(fd, buffer, size);
#ifdef __APPLE__
    /* On Darwin the default Rustix backend reaches libc read. Consume the
     * trigger byte before returning the fault so it cannot leak to the next
     * shell. */
    if (fd == STDIN_FILENO && result == 1) {
        unsigned char received = *(unsigned char *)buffer;
        if (received == 0x1d) {
            errno = EIO;
            return -1;
        }
        if (received == 0x1c) return 0;
    }
#endif
    return result;
}

static int fail_frame(int fd) {
    if (fd != STDOUT_FILENO || unlink(".fail-frame") != 0) return 0;
    errno = EIO;
    return 1;
}

HOOK(ssize_t, write, (int fd, const void *buffer, size_t size)) {
    if (fail_frame(fd)) return -1;
    return ORIGINAL(write)(fd, buffer, size);
}

HOOK(ssize_t, writev, (int fd, const struct iovec *iov, int count)) {
    if (fail_frame(fd)) return -1;
    return ORIGINAL(writev)(fd, iov, count);
}

static int names_fixture(const char *path) {
    const char *slash = strrchr(path, '/');
    return strcmp(slash ? slash + 1 : path, "lifecycle.bin") == 0;
}

/* Hold the calling thread while `pause` exists, after creating `reached` so
 * the supervisor knows where it stopped. Returns 1 to proceed, or -1. */
static int hold_while(const char *pause, const char *reached) {
    int marker = open(reached, O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (marker == -1) return -1;
    close(marker);
    for (int attempt = 0; attempt < 500; ++attempt) {
        if (access(pause, F_OK) != 0) return 1;
        nanosleep(&(struct timespec){.tv_nsec = 10000000}, NULL);
    }
    errno = ETIMEDOUT;
    return -1;
}

/* While .no-exchange exists, the filesystem cannot exchange lifecycle.bin,
 * so F9 takes the fallback publication through a reservation. */
static int exchange_refused(const char *to) {
    if (!names_fixture(to) || access(".no-exchange", F_OK) != 0) return 0;
    errno = EINVAL;
    return 1;
}

/* Fail or hold the publication of lifecycle.bin. Returns 1 to proceed with the
 * original call and -1 with errno set to refuse it. Publication is a rename
 * or, where the filesystem supports it, an exchange of the two entries. */
static int replacement_fault(const char *to) {
    if (!names_fixture(to)) return 1;
    if (unlink(".fail-replacement") == 0) {
        errno = ENOSPC;
        return -1;
    }
    if (access(".pause-replacement", F_OK) == 0) return hold_while(".pause-replacement", ".replacing");
    return 1;
}

/* While .pause-link exists, hold the link that publishes lifecycle.bin.
 * The fallback has then moved the original into its reservation, so the
 * supervisor can stop the editor where the path is empty. */
static int link_fault(const char *to) {
    if (!names_fixture(to) || access(".pause-link", F_OK) != 0) return 1;
    return hold_while(".pause-link", ".linking");
}

HOOK(int, link, (const char *from, const char *to)) {
    if (link_fault(to) == -1) return -1;
    return ORIGINAL(link)(from, to);
}

HOOK(int, linkat, (int from_dir, const char *from, int to_dir, const char *to, int flags)) {
    if (link_fault(to) == -1) return -1;
    return ORIGINAL(linkat)(from_dir, from, to_dir, to, flags);
}

HOOK(int, rename, (const char *from, const char *to)) {
    if (replacement_fault(to) == -1) return -1;
    return ORIGINAL(rename)(from, to);
}

#ifdef __APPLE__
HOOK(int, renamex_np, (const char *from, const char *to, unsigned int flags)) {
    if ((flags & RENAME_SWAP) && exchange_refused(to)) return -1;
    if (replacement_fault(to) == -1) return -1;
    return ORIGINAL(renamex_np)(from, to, flags);
}
#else
#ifndef RENAME_EXCHANGE
#define RENAME_EXCHANGE (1 << 1)
#endif
HOOK(int, renameat2, (int from_dir, const char *from, int to_dir, const char *to, unsigned int flags)) {
    if ((flags & RENAME_EXCHANGE) && exchange_refused(to)) return -1;
    if (replacement_fault(to) == -1) return -1;
    return ORIGINAL(renameat2)(from_dir, from, to_dir, to, flags);
}
#endif

#ifdef __APPLE__
INTERPOSE(read);
INTERPOSE(write);
INTERPOSE(writev);
INTERPOSE(rename);
INTERPOSE(renamex_np);
INTERPOSE(link);
INTERPOSE(linkat);
#endif
