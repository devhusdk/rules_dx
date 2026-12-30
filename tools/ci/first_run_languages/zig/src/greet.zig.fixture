const std = @import("std");

/// Writes the greeting of one name into `buffer`.
pub fn greet(buffer: []u8, name: []const u8) ![]u8 {
    return std.fmt.bufPrint(buffer, "hello {s}", .{name});
}

test "greets by name" {
    var buffer: [32]u8 = undefined;
    try std.testing.expectEqualStrings("hello world", try greet(&buffer, "world"));
}
