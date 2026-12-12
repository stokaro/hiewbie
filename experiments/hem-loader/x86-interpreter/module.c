#include "probe.h"

static volatile int attached;
static int handle;
static int count;
static Callback gateway;
static GetData data;

int __stdcall DllMain(void *module, u32 reason, void *reserved) {
    (void)module;
    (void)reserved;
    if (reason == 1) attached = 1;
    if (reason == 0) attached = 0;
    return 1;
}

static int __cdecl run(void *input) {
    Invocation *call = input;
    if (!attached || call->size != sizeof(Invocation)) return 1;
    data.size = sizeof(data);
    data.operation = 1;
    data.handle = handle;
    if (gateway(&data) != 0 || data.length != 0x100000080ULL) return 2;
    call->destination = data.cursor + ++count;
    return 0;
}

static int __cdecl unload(void) {
    return attached && count == 2 ? 0 : 1;
}

__declspec(dllexport) int __cdecl Hem_Load(void *input) {
    Host *host = input;
    if (!attached || host->size != sizeof(Host) || !host->gate) return 1;
    if (count != 0) return 3;
    if (host->registration->size != sizeof(Registration)) return 2;
    host->registration->int_size = sizeof(int);
    host->registration->entry = run;
    host->registration->unload = unload;
    handle = host->handle;
    gateway = host->gate;
    return 0;
}
