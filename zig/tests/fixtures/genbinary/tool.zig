const std = @import("std");
const genbinary = @import("genbinary");
const format = @import("format.zig");

pub fn main(init: std.process.Init) !void {
    var buf: [64]u8 = undefined;
    var out: std.Io.File.Writer = .init(.stdout(), init.io, &buf);
    try out.interface.writeAll(genbinary.greeting ++ format.newline);
    try out.interface.flush();
}
