const std = @import("std");
const square = @import("square.zig");

pub fn ofSquare(side: u32) u32 {
    return square.area(side);
}

test "area of a square" {
    try std.testing.expectEqual(9, ofSquare(3));
}
