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

/* Fail or hold the publication of lifecycle.bin. Returns 1 to proceed with the
 * original call and -1 with errno set to refuse it. Publication is a rename
 * or, where the filesystem supports it, an exchange of the two entries. */
static int replacement_fault(const char *to) {
    const char *slash = strrchr(to, '/');
    const char *name = slash ? slash + 1 : to;
    if (strcmp(name, "lifecycle.bin") != 0) return 1;
    if (unlink(".fail-replacement") == 0) {
        errno = ENOSPC;
        return -1;
    }
    if (access(".pause-replacement", F_OK) == 0) {
        int marker = open(".replacing", O_WRONLY | O_CREAT | O_EXCL, 0600);
        if (marker == -1) return -1;
        close(marker);
        for (int attempt = 0; attempt < 500; ++attempt) {
            if (access(".pause-replacement", F_OK) != 0) return 1;
            nanosleep(&(struct timespec){.tv_nsec = 10000000}, NULL);
        }
        errno = ETIMEDOUT;
        return -1;
    }
    return 1;
}

HOOK(int, rename, (const char *from, const char *to)) {
    if (replacement_fault(to) == -1) return -1;
    return ORIGINAL(rename)(from, to);
}

#ifdef __APPLE__
HOOK(int, renamex_np, (const char *from, const char *to, unsigned int flags)) {
    if (replacement_fault(to) == -1) return -1;
    return ORIGINAL(renamex_np)(from, to, flags);
}
#else
HOOK(int, renameat2, (int from_dir, const char *from, int to_dir, const char *to, unsigned int flags)) {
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
#endif
