/* Original MIT-licensed source of the raw code fixtures. build.sh compiles it
   for each architecture and keeps the bytes of the .text section only. */
typedef unsigned char u8;
typedef unsigned int u32;
typedef unsigned long long u64;
typedef __UINTPTR_TYPE__ usize;

static u32 table[256];

void table_init(void) {
    for (u32 index = 0; index < 256; index++) {
        u32 value = index;
        for (int bit = 0; bit < 8; bit++)
            value = value & 1 ? 0xEDB88320u ^ (value >> 1) : value >> 1;
        table[index] = value;
    }
}

u32 checksum(const u8 *data, usize length) {
    u32 value = ~0u;
    while (length--)
        value = table[(value ^ *data++) & 255] ^ (value >> 8);
    return ~value;
}

int compare(const char *left, const char *right) {
    while (*left && *left == *right) {
        left++;
        right++;
    }
    return *(const u8 *)left - *(const u8 *)right;
}

void sort(int *items, int count) {
    for (int next = 1; next < count; next++) {
        int item = items[next], slot = next - 1;
        while (slot >= 0 && items[slot] > item) {
            items[slot + 1] = items[slot];
            slot--;
        }
        items[slot + 1] = item;
    }
}

struct node {
    struct node *left, *right;
    int key;
    u64 weight;
};

struct node *find(struct node *node, int key) {
    while (node && node->key != key)
        node = key < node->key ? node->left : node->right;
    return node;
}

u64 total(const struct node *node) {
    return node ? node->weight + total(node->left) + total(node->right) : 0;
}

static volatile u32 *const port = (u32 *)0x10000000;

void put(char character) {
    while (port[1] & 1)
        ;
    port[0] = character;
}

void put_text(const char *text) {
    while (*text)
        put(*text++);
}

void put_hex(u32 value) {
    for (int shift = 28; shift >= 0; shift -= 4)
        put("0123456789abcdef"[value >> shift & 15]);
}

int parse(const char *text, int *result) {
    int value = 0, negative = 0;
    if (*text == '-') {
        negative = 1;
        text++;
    }
    while (*text >= '0' && *text <= '9')
        value = value * 10 + *text++ - '0';
    *result = negative ? -value : value;
    return *text == 0;
}

int run(int count, char **arguments) {
    int items[16];
    table_init();
    for (int index = 0; index < 16; index++)
        items[index] = index * 7919 & 31;
    sort(items, 16);
    for (int index = 1; index < count; index++) {
        int value;
        if (parse(arguments[index], &value))
            put_hex(value);
        else
            put_text(arguments[index]);
        put_text("\n");
    }
    put_hex(checksum((const u8 *)items, sizeof items));
    return compare(arguments[0], "x");
}
