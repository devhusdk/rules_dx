const std = @import("std");

pub fn double(n: u32) u32 {
    return n * 2;
}

test "double" {
    try std.testing.expectEqual(4, double(2));
}
