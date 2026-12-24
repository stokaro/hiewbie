// A first hiewbie plugin in C. It reports how many bytes are selected.
#define EXPORT(name) __attribute__((export_name(name)))

static unsigned char input[64 * 1024];
static char report[64] = "M Selected bytes: ";

// The version of the interface that this plugin uses.
EXPORT("hiewbie_abi") int abi(void) { return 1; }

// The editor asks for a place for the bytes of the block, 64 KiB at most.
EXPORT("hiewbie_input") unsigned char *place(int length) { return input; }

// The bytes are in their place. Write the report and return its length.
EXPORT("hiewbie_analyze") int analyze(int length) {
    int end = sizeof "M Selected bytes: " - 1;
    int unit = 1;
    while (length / unit >= 10) unit *= 10;
    for (; unit > 0; unit /= 10) report[end++] = '0' + length / unit % 10;
    report[end++] = '\n';
    return end;
}

// The editor asks where the report is.
EXPORT("hiewbie_output") const char *output(void) { return report; }
