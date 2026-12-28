const std = @import("std");
const folders = @import("folders.zig");

test "size" {
    try std.testing.expectEqual(3, folders.size);
}
