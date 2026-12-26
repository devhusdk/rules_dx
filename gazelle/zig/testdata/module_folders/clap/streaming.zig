const args = @import("args.zig");
const clap = @import("../clap.zig");
const parsers = @import("parsers/default.zig");

pub fn next(names: clap.Names, arg: []const u8) bool {
    return !args.isEnd(arg) and parsers.matches(names.long, arg);
}
