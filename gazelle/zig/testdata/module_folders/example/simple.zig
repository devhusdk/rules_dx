const clap = @import("clap");

pub fn main() void {
    _ = clap.streaming.next(.{ .long = "help" }, "help");
}
