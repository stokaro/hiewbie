// A first hiewbie plugin in D. It reports how many bytes are selected.
extern (C):

private __gshared ubyte[64 * 1024] input;
private __gshared char[64] report;

// The version of the interface that this plugin uses.
export int hiewbie_abi() { return 1; }

// The editor asks for a place for the bytes of the block, 64 KiB at most.
export ubyte* hiewbie_input(int length) { return input.ptr; }

// The bytes are in their place. Write the report and return its length.
export int hiewbie_analyze(int length)
{
    static immutable text = "M Selected bytes: ";
    int end = 0;
    foreach (character; text) report[end++] = character;
    int unit = 1;
    while (length / unit >= 10) unit *= 10;
    for (; unit > 0; unit /= 10) report[end++] = cast(char)('0' + length / unit % 10);
    report[end++] = '\n';
    return end;
}

// The editor asks where the report is.
export char* hiewbie_output() { return report.ptr; }
