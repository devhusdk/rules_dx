//! A test that its own runner runs.

const std = @import("std");

test "adds" {
    try std.testing.expectEqual(2, 1 + 1);
}
