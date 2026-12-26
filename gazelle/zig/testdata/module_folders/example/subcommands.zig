const clap = @import("clap");

pub fn main() void {
    _ = clap.streaming.next(.{ .long = "run" }, "run");
}
