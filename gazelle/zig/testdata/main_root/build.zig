const std = @import("std");

pub fn build(b: *std.Build) void {
    _ = b.addModule("mylib", .{ .root_source_file = b.path("src/main.zig") });
}
