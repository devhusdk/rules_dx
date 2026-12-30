const c = @import("c");

pub fn main() !void {
    if (!c.allocates()) return error.OutOfMemory;
}
