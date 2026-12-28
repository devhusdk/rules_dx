const std = @import("std");

test "name" {
    var buffer: [16]u8 = undefined;
    const name = try std.Io.Dir.cwd().readFile(std.testing.io, "files/testdata/name.txt", &buffer);
    try std.testing.expectEqualStrings("Ada\n", name);
}
