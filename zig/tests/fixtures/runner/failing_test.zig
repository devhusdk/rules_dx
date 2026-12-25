const std = @import("std");

test "before" {}

test "failing" {
    try std.testing.expectEqual(1, 2);
}

test "after" {}
