const std = @import("std");
const names = @import("names.zig");

test "one name" {
    try std.testing.expectEqual(@as(usize, 6), names.count());
}
