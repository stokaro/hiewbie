// A first hiewbie plugin in C++. It reports how many bytes are selected.
#define EXPORT(name) extern "C" __attribute__((export_name(name)))

static unsigned char input[64 * 1024];
static char report[64];

// Writes text and numbers one after another.
struct Writer {
    char *end = report;

    Writer &operator<<(const char *text) {
        while (*text) *end++ = *text++;
        return *this;
    }

    Writer &operator<<(int number) {
        if (number >= 10) *this << number / 10;
        *end++ = static_cast<char>('0' + number % 10);
        return *this;
    }
};

// The version of the interface that this plugin uses.
EXPORT("hiewbie_abi") int abi() { return 1; }

// The editor asks for a place for the bytes of the block, 64 KiB at most.
EXPORT("hiewbie_input") unsigned char *place(int) { return input; }

// The bytes are in their place. Write the report and return its length.
EXPORT("hiewbie_analyze") int analyze(int length) {
    Writer writer;
    writer << "M Selected bytes: " << length << "\n";
    return static_cast<int>(writer.end - report);
}

// The editor asks where the report is.
EXPORT("hiewbie_output") const char *output() { return report; }
