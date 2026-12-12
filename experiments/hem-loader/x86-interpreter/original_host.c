#include "probe.h"

// Research host for the two pinned DLLs. The document and staged writes live
// entirely inside the fixture. The guest address checks are not a sandbox.

__declspec(dllimport) void *__stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(void *, const char *);
__declspec(dllimport) int __stdcall FreeLibrary(void *);
__declspec(dllimport) void *__stdcall GetStdHandle(int);
__declspec(dllimport) int __stdcall WriteFile(void *, const char *, u32, u32 *, void *);
__declspec(dllimport) void __stdcall ExitProcess(u32);
#if defined(PROBE_INTERACTIVE) || defined(PROBE_LIVE_DOCUMENT)
__declspec(dllimport) void *__stdcall CreateFileA(const char *, u32, u32, void *, u32, u32, void *);
__declspec(dllimport) int __stdcall ReadFile(void *, char *, u32, u32 *, void *);
__declspec(dllimport) int __stdcall CloseHandle(void *);
#endif

#pragma pack(push, 1)
typedef struct {
    int size;
    int operation;
    int handle;
} Packet;
typedef struct {
    Packet header;
    u64 offset;
    unsigned char *data;
    u32 count;
} Transfer;
typedef struct {
    Packet header;
    u64 requested;
    u64 result;
} Address;
typedef struct {
    Packet header;
    u32 count;
    unsigned char *memory;
} Allocation;
typedef struct {
    Packet header;
    unsigned char *memory;
} Release;
typedef struct {
    Packet header;
    const char *title;
    const char *text;
} Message;
typedef struct {
    Packet header;
    const char *title;
    char *text;
    int limit;
    int length;
    int hex;
} DualPrompt;
typedef struct {
    int size;
    u32 activation;
    u32 return_actions;
    u64 destination;
    unsigned char return_mode;
    unsigned char reserved[3];
    u32 columns, lines;
    unsigned char remainder[108];
} OriginalCall;
#pragma pack(pop)
_Static_assert(sizeof(OriginalCall) == sizeof(Invocation), "call layout");

enum {
    GET_DOCUMENT = 1,
    ALLOCATE_GUEST = 3,
    RELEASE_GUEST = 4,
    ENABLE_WRITES = 5,
    READ_DOCUMENT = 6,
    WRITE_DOCUMENT = 7,
    MESSAGE = 8,
    WAIT_OPEN = 12,
    WAIT_CLOSE = 13,
    KEY_BREAK = 14,
    INPUT_ASCII_HEX = 16,
    PHYSICAL_TO_DISPLAY = 21,
    DISPLAY_TO_PHYSICAL = 22,
    RELOAD_REQUESTED = 2,
};

enum {
    PE_HEADER = 0x80,
    ENTRY_FIELD = 0xa8,
    PE_HEADERS_WRITE = 0xf8,
    TEXT_FILE_OFFSET = 0x200,
    TEXT_FILE_END = 0x400,
    TEXT_ADDRESS = 0x401000,
    EDIT_OFFSET = 0x210,
    BLOCK_BYTES = 4,
    STACK_WINDOW = 16 * 1024,
};

#ifdef PROBE_XOR
#define MODULE "xorblock.hem"
#define MODULE_SIZE 0xc000
#else
#define MODULE "peentrypointhere.hem"
#define MODULE_SIZE 0x3000
#endif

#ifndef PROBE_POLICY
#define PROBE_POLICY 0
#endif
enum { ACCEPT, CANCEL, READ_ONLY };
_Static_assert(PROBE_POLICY >= ACCEPT && PROBE_POLICY <= READ_ONLY, "probe policy");
static unsigned char baseline[1024], staged[1024], heap[256];
static Host host;
static OriginalCall call;
static u32 module_base, stack_anchor;
static unsigned calls, reads, writes;
static int opened, active;
static u32 allocated_bytes;

static void emit(const char *text, u32 length) {
    u32 written = 0;
    if (!WriteFile(GetStdHandle(-11), text, length, &written, 0) || written != length) {
        ExitProcess(90);
    }
}
#define LINE(s) emit(s "\n", sizeof(s))

static void record_values(const char *name, u32 name_size, u32 size, u32 value) {
    const char digits[] = "0123456789ABCDEF";
    char line[] = "00000000 00000000\n";
    for (u32 i = 0; i < 8; ++i) {
        line[i] = digits[(size >> (28 - i * 4)) & 15];
        line[9 + i] = digits[(value >> (28 - i * 4)) & 15];
    }
    emit(name, name_size);
    emit(line, sizeof(line) - 1);
}

#define record(s, a, b) record_values(s, sizeof(s) - 1, a, b)

static int prompt_accepted(void) {
#ifdef PROBE_INTERACTIVE
    // The browser fixture implements this exact name as a read-only reply to
    // the current HEM prompt. The bytes do not come from a host file.
    void *reply = CreateFileA("Z:\\hem-prompt", 0x80000000u, 1, 0, 3, 0x80, 0);
    char answer = 0;
    u32 count = 0;
    if (reply == (void *)0xffffffffu || !ReadFile(reply, &answer, 1, &count, 0) ||
        !CloseHandle(reply) || count != 1 || (answer != 'Y' && answer != 'N')) {
        ExitProcess(91);
    }
    return answer == 'Y';
#else
    return PROBE_POLICY != CANCEL;
#endif
}

#ifdef PROBE_EDIT_REPORT
static void record_baseline(void) {
    const char digits[] = "0123456789ABCDEF";
    char line[2 * sizeof(baseline) + 1];
    for (u32 i = 0; i < sizeof(baseline); ++i) {
        line[2 * i] = digits[baseline[i] >> 4];
        line[2 * i + 1] = digits[baseline[i] & 15];
    }
    line[sizeof(line) - 1] = '\n';
    emit("baseline ", sizeof("baseline ") - 1);
    emit(line, sizeof(line));
}
#endif

static int contains(u32 base, u32 size, const void *pointer, u32 count) {
    u32 at = (u32)pointer;
    return at >= base && at - base <= size && count <= size - (at - base);
}

static int guest_span(const void *p, u32 count) {
    return contains(module_base, MODULE_SIZE, p, count) ||
           (stack_anchor >= STACK_WINDOW &&
            contains(stack_anchor - STACK_WINDOW, STACK_WINDOW, p, count)) ||
           (allocated_bytes && contains((u32)heap, allocated_bytes, p, count));
}

static int gateway(void *input) {
    if (++calls > 48 || !active || !guest_span(input, sizeof(Packet))) {
        LINE("denied callback context");
        return -1;
    }
    Packet *packet = input;
    record("gate ", (u32)packet->operation, (u32)packet->size);
    if (packet->size < (int)sizeof(Packet) || packet->size > 832 ||
        !guest_span(packet, (u32)packet->size) || packet->handle != host.handle) {
        return -1;
    }
    switch (packet->operation) {
    case GET_DOCUMENT: {
        if (packet->size != sizeof(GetData)) {
            return -1;
        }
        GetData *request = input;
        const char name[] = "fixture.exe";
        for (u32 i = 0; i < sizeof(name); ++i) {
            request->name[i] = name[i];
        }
        request->length = sizeof(baseline);
        request->cursor = EDIT_OFFSET;
#ifdef PROBE_XOR
        const u32 block_fields[] = {EDIT_OFFSET, EDIT_OFFSET + BLOCK_BYTES - 1, BLOCK_BYTES};
        for (u32 field = 0; field < 3; ++field) {
            for (u32 i = 0; i < 4; ++i) {
                request->unused_trailing[field * 8 + i] =
                    (unsigned char)(block_fields[field] >> (8 * i));
                request->unused_trailing[field * 8 + i + 4] = 0;
            }
        }
#endif
        return 0;
    }
    case ALLOCATE_GUEST: {
        if (packet->size != sizeof(Allocation) || allocated_bytes) {
            return -1;
        }
        Allocation *request = input;
        if (request->count > sizeof(heap) || !request->count) {
            return -1;
        }
        allocated_bytes = request->count;
        request->memory = heap;
        return 0;
    }
    case RELEASE_GUEST: {
        if (packet->size != sizeof(Release) || !allocated_bytes ||
            ((Release *)input)->memory != heap) {
            return -1;
        }
        allocated_bytes = 0;
        return 0;
    }
    case ENABLE_WRITES:
        if (packet->size != sizeof(Packet)) {
            return -1;
        }
        if (PROBE_POLICY == READ_ONLY) {
            return -17;
        }
        opened = 1;
        return 0;
    case READ_DOCUMENT:
    case WRITE_DOCUMENT: {
        if (packet->size != sizeof(Transfer)) {
            return -1;
        }
        Transfer *request = input;
        if (request->offset > sizeof(staged) || request->count > sizeof(staged) - request->offset ||
            !guest_span(request->data, request->count)) {
            return -1;
        }
        u32 offset = (u32)request->offset;
        record("transfer ", offset, request->count);
        if (packet->operation == READ_DOCUMENT) {
            ++reads;
            for (u32 i = 0; i < request->count; ++i) {
                request->data[i] = staged[offset + i];
            }
        } else {
#ifdef PROBE_XOR
            if (!opened || offset != EDIT_OFFSET || request->count != BLOCK_BYTES) {
                return -1;
            }
#else
            if (!opened || offset != PE_HEADER || request->count != PE_HEADERS_WRITE) {
                return -1;
            }
            // This module rewrites the PE header. Only the expected entry
            // point byte may differ before any guest output is staged.
            for (u32 i = 0; i < request->count; ++i) {
                unsigned char expected = baseline[offset + i];
                if (offset + i == ENTRY_FIELD) {
                    expected = 0x10;
                }
                if (request->data[i] != expected) {
                    return -1;
                }
            }
#endif
            ++writes;
            for (u32 i = 0; i < request->count; ++i) {
                staged[offset + i] = request->data[i];
            }
            return 0;
        }
        return (int)request->count;
    }
    case MESSAGE:
        if (packet->size != sizeof(Message)) {
            return -1;
        }
        LINE("guest message requested");
        return prompt_accepted() ? 'Y' : 'N';
    case INPUT_ASCII_HEX: {
        if (packet->size != sizeof(DualPrompt)) {
            return -1;
        }
        DualPrompt *request = input;
        if (request->limit < 1 || request->limit > 20 ||
            !guest_span(request->text, (u32)request->limit)) {
            return -1;
        }
        if (!prompt_accepted()) {
            return 0;
        }
        request->text[0] = 'A';
        request->length = 1;
        request->hex = 0;
        return 1;
    }
    case WAIT_OPEN:
    case WAIT_CLOSE:
    case KEY_BREAK:
        return 0;
    case PHYSICAL_TO_DISPLAY:
    case DISPLAY_TO_PHYSICAL: {
        if (packet->size != sizeof(Address)) {
            return -1;
        }
        Address *request = input;
        record("map ", (u32)(request->requested >> 32), (u32)request->requested);
        if (packet->operation == DISPLAY_TO_PHYSICAL && request->requested >= TEXT_ADDRESS &&
            request->requested < TEXT_ADDRESS + TEXT_FILE_END - TEXT_FILE_OFFSET) {
            request->result = request->requested - TEXT_ADDRESS + TEXT_FILE_OFFSET;
            return 0;
        }
        if (packet->operation == PHYSICAL_TO_DISPLAY && request->requested >= TEXT_FILE_OFFSET &&
            request->requested < TEXT_FILE_END) {
            request->result = request->requested - TEXT_FILE_OFFSET + TEXT_ADDRESS;
            return 0;
        }
        request->result = (u64)-1;
        return -1;
    }
    default:
        LINE("unsupported gateway service");
        return -1;
    }
}

#ifdef PROBE_LIVE_DOCUMENT
static void read_snapshot(void) {
    void *file = CreateFileA("hem-document", 0x80000000u, 1, 0, 3, 0x80, 0);
    u32 count = 0;
    if (file == (void *)0xffffffffu ||
        !ReadFile(file, (char *)baseline, sizeof(baseline), &count, 0) ||
        count != sizeof(baseline)) {
        ExitProcess(92);
    }
    char extra = 0;
    if (!ReadFile(file, &extra, 1, &count, 0) || !CloseHandle(file) || count != 0) {
        ExitProcess(92);
    }
}
#else
static void field(u32 offset, u32 value, u32 width) {
    for (u32 i = 0; i < width; ++i) {
        baseline[offset + i] = (unsigned char)(value >> (8 * i));
    }
}

static void generate_snapshot(void) {
    field(0, 0x5a4d, 2);
    field(0x3c, 0x80, 4);
    field(0x80, 0x4550, 4);
    field(0x84, 0x14c, 2);
    field(0x86, 1, 2);
    field(0x94, 0xe0, 2);
    field(0x96, 0x0102, 2);
    field(0x98, 0x10b, 2);
    field(0x9c, 0x200, 4);
    field(0xa8, 0x1000, 4);
    field(0xac, 0x1000, 4);
    field(0xb4, 0x400000, 4);
    field(0xb8, 0x1000, 4);
    field(0xbc, 0x200, 4);
    field(0xc0, 4, 2);
    field(0xc8, 4, 2);
    field(0xd0, 0x2000, 4);
    field(0xd4, 0x200, 4);
    field(0xdc, 3, 2);
    field(0xe0, 0x100000, 4);
    field(0xe4, 0x1000, 4);
    field(0xe8, 0x100000, 4);
    field(0xec, 0x1000, 4);
    field(0xf4, 16, 4);
    field(0x178, 0x7865742e, 4);
    field(0x17c, 0x74, 1);
    field(0x180, 0x200, 4);
    field(0x184, 0x1000, 4);
    field(0x188, 0x200, 4);
    field(0x18c, 0x200, 4);
    field(0x19c, 0x60000020, 4);
    field(0x200, 0xc3, 1);
    field(0x210, 0xddccbbaa, 4);
}
#endif

static void fixture(void) {
#ifdef PROBE_LIVE_DOCUMENT
    read_snapshot();
#else
    generate_snapshot();
#endif
#ifdef PROBE_EDIT_REPORT
    record_baseline();
#endif
    for (u32 i = 0; i < sizeof(staged); ++i) {
        staged[i] = baseline[i];
    }
}

void __cdecl start(void) {
    unsigned char anchor;
    stack_anchor = (u32)&anchor + 512;
    fixture();
    LINE("fixture ready");
    void *module = LoadLibraryA(MODULE);
    if (!module) {
        ExitProcess(10);
    }
    LINE("module loaded");
    module_base = (u32)module;
    Load load = (Load)GetProcAddress(module, "Hem_Load");
    if (!load || !contains(module_base, MODULE_SIZE, (const void *)load, 1)) {
        ExitProcess(11);
    }
    host.size = sizeof(host);
    host.versions[0] = 0;
    host.versions[1] = 0x48;
    host.versions[2] = 8;
    host.versions[3] = 0x63;
    host.gate = gateway;
    host.handle = 17;
    int result = load(&host);
    u32 registration_size = 0;
    if (contains(module_base, MODULE_SIZE, host.registration, sizeof(Registration))) {
        registration_size = host.registration->size;
    }
    record("init ", (u32)result, registration_size);
    if (result != 0 ||
        !contains(module_base, MODULE_SIZE, host.registration, sizeof(Registration)) ||
        host.registration->size != sizeof(Registration) || host.registration->int_size != 4 ||
        !contains(module_base, MODULE_SIZE, (const void *)host.registration->entry, 1)) {
        ExitProcess(12);
    }
    LINE("initialized");
    const unsigned char *flags = host.registration->unused;
    record("flags ", (u32)flags[0] | (u32)flags[1] << 8 | (u32)flags[2] << 16 | (u32)flags[3] << 24,
           0);
    call.size = sizeof(call);
#ifdef PROBE_XOR
    call.activation = 0x80000202;
#else
    call.activation = 0x204;
#endif
    call.columns = 80;
    call.lines = 25;
    active = 1;
    result = host.registration->entry(&call);
    active = 0;
    record("entry ", result, call.return_actions);
    record("counts ", reads, writes);
    if (host.registration->unload) {
        if (!contains(module_base, MODULE_SIZE, (const void *)host.registration->unload, 1)) {
            ExitProcess(16);
        }
        record("unload ", host.registration->unload(), 0);
    } else {
        LINE("no HEM unload callback");
    }
    if (!FreeLibrary(module)) {
        ExitProcess(17);
    }
    LINE("FreeLibrary returned success");
    if (PROBE_POLICY == ACCEPT) {
        if (result < 0 || writes != 1 || call.return_actions != RELOAD_REQUESTED) {
            ExitProcess(14);
        }
    } else {
#ifdef PROBE_XOR
        const u32 expected_actions = PROBE_POLICY == CANCEL ? RELOAD_REQUESTED : 0;
#else
        const u32 expected_actions = 0;
#endif
        if (writes != 0 || call.return_actions != expected_actions || opened || allocated_bytes) {
            ExitProcess(14);
        }
    }
    for (u32 i = 0; i < sizeof(staged); ++i) {
        unsigned char expected = baseline[i];
#ifdef PROBE_XOR
        if (PROBE_POLICY == ACCEPT && i >= EDIT_OFFSET && i < EDIT_OFFSET + BLOCK_BYTES) {
            expected ^= 'A';
        }
#else
        if (PROBE_POLICY == ACCEPT && i == ENTRY_FIELD) {
            expected = 0x10;
        }
#endif
        if (staged[i] != expected) {
            record("bad byte ", i, staged[i]);
            ExitProcess(15);
        }
#ifdef PROBE_EDIT_REPORT
        if (staged[i] != baseline[i]) {
            record("patch ", i, ((u32)baseline[i] << 8) | staged[i]);
        }
#endif
    }
    if (PROBE_POLICY == ACCEPT) {
        LINE("staged bytes match the expected patch");
    } else {
        LINE("staged bytes match the original document");
    }
    ExitProcess(0);
}
