typedef unsigned int u32;
typedef unsigned long long u64;
typedef int (__cdecl *Callback)(void *);
typedef int (__cdecl *Unload)(void);
typedef int (__cdecl *Load)(void *);

#pragma pack(push, 1)
typedef struct {
    int size;
    unsigned short int_size;
    unsigned short reserved;
    unsigned char versions[4];
    unsigned char unused[8];
    Callback entry;
    Unload unload;
    unsigned char unused_trailing[240];
} Registration;

typedef struct {
    int size;
    unsigned char versions[4];
    Callback gate;
    int handle;
    unsigned char reserved[260];
    Registration *registration;
    unsigned char unused_trailing[16];
} Host;

typedef struct {
    int size;
    unsigned char unused[8];
    u64 destination;
    unsigned char unused_trailing[120];
} Invocation;

// Test the legacy GetData fields through the five 64-bit values.
typedef struct {
    int size;
    int operation;
    int handle;
    unsigned char name[260];
    u64 length;
    u64 cursor;
    unsigned char unused_trailing[24];
} GetData;

typedef struct {
    int size;
    int operation;
    Callback callback;
    int depth;
    int callback_value;
} NestedCall;
#pragma pack(pop)

_Static_assert(sizeof(Registration) == 268, "registration layout");
_Static_assert(sizeof(Host) == 296, "host layout");
_Static_assert(sizeof(Invocation) == 140, "invocation layout");
_Static_assert(sizeof(GetData) == 312, "GetData layout");
_Static_assert(sizeof(NestedCall) == 20, "NestedCall layout");
