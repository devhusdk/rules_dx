const std = @import("std");
const greet = @import("greet.zig");

pub fn main() !void {
    var buffer: [32]u8 = undefined;
    std.log.info("{s}", .{try greet.greet(&buffer, "world")});
}

test {
    _ = greet;
}
