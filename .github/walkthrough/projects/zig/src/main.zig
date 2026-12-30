const std = @import("std");
const greet = @import("greet.zig");

pub fn main() !void {
    var buffer: [32]u8 = undefined;
    std.debug.print("{s}\n", .{try greet.greet(&buffer, "world")});
}
