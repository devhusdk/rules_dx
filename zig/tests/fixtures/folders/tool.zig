const std = @import("std");
const folders = @import("folders");

pub fn main(init: std.process.Init) !void {
    var buf: [64]u8 = undefined;
    var out: std.Io.File.Writer = .init(.stdout(), init.io, &buf);
    try out.interface.writeAll(folders.greeting.text ++ "\n");
    try out.interface.flush();
}
