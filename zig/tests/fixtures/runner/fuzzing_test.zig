const std = @import("std");

fn check(_: void, smith: *std.testing.Smith) anyerror!void {
    try std.testing.expect(smith.value(u8) <= 255);
}

test "fuzzing" {
    try std.testing.fuzz({}, check, .{});
}
