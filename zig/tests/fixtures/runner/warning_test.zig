const std = @import("std");

test "warning" {
    std.log.warn("logged warning", .{});
    std.log.info("logged info", .{});
}
