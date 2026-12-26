const std = @import("std");

pub const first = "hello";
pub const second = std.mem.trim(u8, @embedFile("second.txt"), "\n");
