const std = @import("std");

test "logging" {
    std.log.err("logged error", .{});
}
