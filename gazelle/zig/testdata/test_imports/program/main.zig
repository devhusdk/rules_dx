const std = @import("std");
const names = @import("names.zig");

pub fn main() void {
    std.debug.print("{d}\n", .{names.count()});
}
