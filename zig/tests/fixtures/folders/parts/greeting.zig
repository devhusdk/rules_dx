const root = @import("../root.zig");
const words = @import("words/words.zig");

pub const text = words.first ++ root.separator ++ words.second;
