const std = @import("std");

pub fn matches(long: []const u8, arg: []const u8) bool {
    return std.mem.eql(u8, long, arg);
}
