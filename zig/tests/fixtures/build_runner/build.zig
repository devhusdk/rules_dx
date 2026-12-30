const std = @import("std");

pub fn build(b: *std.Build) void {
    const web = b.addModule("web", .{ .root_source_file = b.path("src/web.zig") });
    const tests = b.addTest(.{ .root_module = web, .test_runner = .{ .path = b.path("runner.zig"), .mode = .simple } });
    b.step("test", "Run tests").dependOn(&b.addRunArtifact(tests).step);
}
