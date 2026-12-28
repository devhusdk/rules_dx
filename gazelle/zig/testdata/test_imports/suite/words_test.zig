const std = @import("std");
const helper = @import("helper.zig");

test "word" {
    try std.testing.expectEqualStrings("Ada", helper.word);
}
