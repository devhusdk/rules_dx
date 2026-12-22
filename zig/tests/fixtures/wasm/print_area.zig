const std = @import("std");
const area = @import("area");

pub fn main(init: std.process.Init) !void {
    var out_buf: [16]u8 = undefined;
    var out: std.Io.File.Writer = .init(.stdout(), init.io, &out_buf);
    try out.interface.print("{d}\n", .{area.area(6, 7)});
    try out.interface.flush();
}
