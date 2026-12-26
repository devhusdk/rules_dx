const std = @import("std");

pub fn isEnd(arg: []const u8) bool {
    return std.mem.eql(u8, arg, "--");
}
