const std = @import("std");
const build = @import("build");
const options = @import("options");

test "a test and its dependency each read their own options" {
    try std.testing.expectEqual(@as(u32, 7), build.answer);
    try std.testing.expectEqual(@as(u32, 42), options.answer);
}
