const std = @import("std");

pub const number = "1";

pub fn main(init: std.process.Init) !void {
    var buf: [64]u8 = undefined;
    var out: std.Io.File.Writer = .init(.stdout(), init.io, &buf);
    try out.interface.writeAll("version " ++ number ++ "\n");
    try out.interface.flush();
}
