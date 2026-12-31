const std = @import("std");
const build = @import("build");

pub const answer = build.answer;
pub const greeting = build.greeting;

test "the module reads its options" {
    try std.testing.expectEqual(@as(u32, 42), answer);
    try std.testing.expectEqualStrings("hello", greeting);
}
