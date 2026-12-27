const std = @import("std");

test "leaking" {
    _ = try std.testing.allocator.create(u32);
}
