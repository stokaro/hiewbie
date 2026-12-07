#include "MAPReader.h"

#include <cstdio>
#include <cstring>

// The upstream translation unit also references this from its unused GCC MAP path.
void linearAddressToSymbolAddr(MapFile::MAPSymbol& symbol, unsigned long) {
    symbol.addr = static_cast<unsigned long>(-1);
}

struct ExpectedRow {
    unsigned long offset;
    const char* name;
};

static bool check_rows(const char* cursor, const char* end) {
    const ExpectedRow expected[] = {
        {1, "<-Probe@Open"},
        {1, "->Notify"},
        {2, "->Caller"},
        {3, "*Button"},
    };
    constexpr size_t expected_count = sizeof(expected) / sizeof(expected[0]);
    constexpr unsigned long code_base = 0x401000;
    size_t count = 0;
    bool in_publics = false;
    while ((cursor = MapFile::skipSpaces(cursor, end)) < end) {
        const char* line = cursor;
        cursor = MapFile::findEOL(line, end);
        const size_t length = cursor - line;
        if (length > 120) {
            return false;
        }
        if (!in_publics) {
            const auto section = MapFile::recognizeSectionStart(line, length);
            if (section == MapFile::NO_SECTION) {
                continue;
            }
            // The upstream prefix check labels this short Borland header MSVC_MAP.
            // The plugin calls parseMsSymbolLine for both classifications.
            if (section != MapFile::MSVC_MAP) {
                std::fprintf(stderr, "Unexpected public table classification: %d\n", section);
                return false;
            }
            std::puts("TABLE Address Publics by Value, reader route MSVC_MAP");
            in_publics = true;
            continue;
        }

        MapFile::MAPSymbol symbol{};
        const auto result = MapFile::parseMsSymbolLine(symbol, line, length, 14, 1);
        if (result == MapFile::FINISHING_LINE) {
            return count == expected_count;
        }
        if (result != MapFile::SYMBOL_LINE || count >= expected_count ||
            symbol.seg != 0 || symbol.addr != expected[count].offset ||
            std::strcmp(symbol.name, expected[count].name) != 0) {
            std::fprintf(stderr, "Unexpected reader result %d for row %zu\n", result, count + 1);
            return false;
        }
        std::printf("ROW segment_index=%lu offset=0x%08lX va=0x%08lX name=%s\n",
                    symbol.seg, symbol.addr, code_base + symbol.addr, symbol.name);
        ++count;
    }
    return false;
}

int main(int argc, char** argv) {
    if (argc != 2) {
        return 2;
    }
    char* mapped = nullptr;
    size_t size = 0;
    if (MapFile::openMAP(argv[1], mapped, size) != MapFile::OPEN_NO_ERROR) {
        std::fputs("Could not open the authored MAP fixture\n", stderr);
        return 1;
    }
    const bool passed = size <= 512 && check_rows(mapped, mapped + size);
    MapFile::closeMAP(mapped);
    if (!passed) {
        std::fputs("The reader did not return all four expected rows\n", stderr);
        return 1;
    }
    std::puts("PASS: four expected rows, three marker forms");
    return 0;
}
