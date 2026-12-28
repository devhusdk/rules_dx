const std = @import("std");
const library = @import("library.zig");

test "one" {
    try std.testing.expectEqual(@as(usize, 1), library.one());
}
