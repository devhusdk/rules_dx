const std = @import("std");
const builtin = @import("builtin");
const area = @import("area");

pub fn main() void {
    std.log.info("{d}", .{area.ofSquare(3)});
}

test "a program can use its library" {
    try std.testing.expectEqual(4, area.ofSquare(2));
}

test "the options of the test reach the program" {
    try std.testing.expect(builtin.single_threaded);
}
