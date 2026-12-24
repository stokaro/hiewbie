//! A first hiewbie plugin in Zig. It reports how many bytes are selected.
const std = @import("std");

var input: [64 * 1024]u8 = undefined;
var report: [64]u8 = undefined;

/// The version of the interface that this plugin uses.
export fn hiewbie_abi() i32 {
    return 1;
}

/// The editor asks for a place for the bytes of the block, 64 KiB at most.
export fn hiewbie_input(_: u32) [*]u8 {
    return &input;
}

/// The bytes are in their place. Write the report and return its length.
export fn hiewbie_analyze(length: u32) usize {
    const text = std.fmt.bufPrint(&report, "M Selected bytes: {d}\n", .{length}) catch unreachable;
    return text.len;
}

/// The editor asks where the report is.
export fn hiewbie_output() [*]const u8 {
    return &report;
}
