const builtin = @import("builtin");
const std = @import("std");
const area = @import("area");

const allocator = std.testing.allocator;
const expect = std.testing.expect;
const expectEqualStrings = std.testing.expectEqualStrings;

fn variable(name: []const u8) ![]u8 {
    return std.testing.environ.getAlloc(allocator, name);
}

test "the module is built for WASI" {
    try expect(builtin.os.tag == .wasi);
}

test "a zig_library links for WASI" {
    try std.testing.expectEqual(@as(u32, 42), area.area(6, 7));
}

test "the guest sees only declared variables" {
    const declared = try variable("DX_WASI_DECLARED");
    defer allocator.free(declared);
    try expectEqualStrings("declared", declared);
    try std.testing.expectError(error.EnvironmentVariableMissing, variable("TEST_TMPDIR"));
}

test "the guest reads declared data" {
    const path = try variable("DX_WASI_INPUT");
    defer allocator.free(path);
    var buf: [32]u8 = undefined;
    const input = try std.Io.Dir.cwd().readFile(std.testing.io, path, &buf);
    try expectEqualStrings("staged input\n", input);
}
