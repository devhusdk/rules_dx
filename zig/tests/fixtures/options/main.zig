const build = @import("build");
const options = @import("options");

comptime {
    if (!build.quiet or options.answer != 42) @compileError("options were not read");
}

pub fn main() void {}
