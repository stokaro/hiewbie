#include "probe.h"

static volatile int attached;
#ifndef PROBE_NESTED_CALLBACK
static int handle;
#endif
static int count;
static Callback gateway;
#ifndef PROBE_NESTED_CALLBACK
static GetData data;
#endif

#ifdef PROBE_NESTED_CALLBACK
static int __cdecl nested_callback(void *input) {
    NestedCall *call = input;
    if (call->size != sizeof(NestedCall) || call->depth != 1) return -1;
    call->callback_value = 0x159;
    return 37;
}
#endif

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
#ifdef PROBE_NESTED_CALLBACK
    NestedCall nested = {sizeof(nested), 2, nested_callback, 0, 0};
    if (gateway(&nested) != 0 || nested.callback_value != 0x159) return 2;
    call->destination = 0x100000040ULL + 2 * ++count;
#else
    data.size = sizeof(data);
    data.operation = 1;
    data.handle = handle;
    if (gateway(&data) != 0 || data.length != 0x100000080ULL) return 2;
    call->destination = data.cursor + ++count;
#endif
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
#ifndef PROBE_NESTED_CALLBACK
    handle = host->handle;
#endif
    gateway = host->gate;
    return 0;
}
