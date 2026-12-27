const std = @import("std");
const textkit = @import("textkit");

pub fn main() void {
    std.log.info("{d}", .{textkit.add(1, 2)});
}
