#include "probe.h"

__declspec(dllimport) void *__stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(void *, const char *);
__declspec(dllimport) int __stdcall FreeLibrary(void *);
__declspec(dllimport) void *__stdcall GetStdHandle(int);
__declspec(dllimport) int __stdcall WriteFile(void *, const char *, u32, u32 *, void *);
__declspec(dllimport) void __stdcall ExitProcess(u32);

static Registration registration;
static Host host;
static Invocation call;
static int gateway_calls;
static int gateway_active;
static int nested_callbacks;

static int __cdecl gate(void *input) {
#ifdef PROBE_NESTED_CALLBACK
    NestedCall *packet = input;
    if (packet->size != sizeof(NestedCall) || packet->operation != 2 || !packet->callback || gateway_active) {
        return -1;
    }
    gateway_active = 1;
    packet->depth = 1;
    int result = packet->callback(packet);
    if (!gateway_active || result != 37 || packet->callback_value != 0x159) {
        gateway_active = 0;
        return -1;
    }
    gateway_active = 0;
    ++gateway_calls;
    ++nested_callbacks;
    return 0;
#else
    GetData *packet = input;
    if (packet->size != sizeof(GetData) || packet->operation != 1 || packet->handle != 17) {
        return -1;
    }
    packet->length = 0x100000080ULL;
    packet->cursor = 0x100000040ULL + ++gateway_calls;
    return 0;
#endif
}

static void emit(const char *text, u32 length) {
    u32 written = 0;
    if (!WriteFile(GetStdHandle(-11), text, length, &written, 0) || written != length) {
        ExitProcess(90);
    }
}
#define LINE(s) emit(s "\n", sizeof(s))

void __cdecl start(void) {
    void *module = LoadLibraryA("hemprobe.dll");
    if (!module) ExitProcess(10);
    LINE("loaded PE32 DLL");
    Load load = (Load)GetProcAddress(module, "Hem_Load");
    if (!load) ExitProcess(11);
    host.size = sizeof(host);
    host.gate = gate;
    host.registration = &registration;
    host.handle = 17;
    registration.size = sizeof(registration);
    if (load(&host) != 0 || registration.int_size != 4) ExitProcess(12);
    if (!registration.entry || !registration.unload) ExitProcess(13);
    LINE("Hem_Load registered entry and unload");
    call.size = sizeof(call);
    if (registration.entry(&call) || call.destination != 0x100000042ULL) ExitProcess(14);
    if (registration.entry(&call) || call.destination != 0x100000044ULL) ExitProcess(15);
    if (gateway_calls != 2 || registration.unload()) ExitProcess(16);
#ifdef PROBE_NESTED_CALLBACK
    if (nested_callbacks != 2 || gateway_active) ExitProcess(22);
    LINE("two callbacks returned while their HEM gateway calls were active");
#else
    LINE("two 64-bit gateway round trips and HEM unload passed");
#endif
    if (!FreeLibrary(module)) ExitProcess(17);
    LINE("FreeLibrary returned success");
#ifdef PROBE_NESTED_CALLBACK
    ExitProcess(0);
#else
    void *reopened = LoadLibraryA("hemprobe.dll");
    if (!reopened) ExitProcess(18);
    Load reload = (Load)GetProcAddress(reopened, "Hem_Load");
    if (!reload) ExitProcess(19);
    if (reload(&host) != 0) {
        LINE("reload retained guest state");
        ExitProcess(20);
    }
    LINE("reload started with fresh guest state");
    if (!FreeLibrary(reopened)) ExitProcess(21);
    ExitProcess(0);
#endif
}
