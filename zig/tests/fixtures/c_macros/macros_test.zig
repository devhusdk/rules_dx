const std = @import("std");
const builtin = @import("builtin");
const c = @import("c");

test "C headers see the build mode" {
    const asserts = switch (builtin.mode) {
        .Debug, .ReleaseSafe => 1,
        .ReleaseFast, .ReleaseSmall => 0,
    };
    try std.testing.expectEqual(asserts, c.kAsserts);
}

test "C headers see the target platform" {
    const windows = @intFromBool(builtin.os.tag == .windows);
    try std.testing.expectEqual(windows, c.kWindows);
    try std.testing.expectEqual(@sizeOf(*anyopaque), c.kPointerBytes);
}

test "C headers see the glibc version of the target" {
    const minor = if (builtin.target.isGnuLibC()) builtin.os.version_range.linux.glibc.minor else 0;
    try std.testing.expectEqual(minor, c.kGlibcMinor);
}

test "C headers see the standard library" {
    try std.testing.expect(c.kStdioBufferBytes >= 256);
}
