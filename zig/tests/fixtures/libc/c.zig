const std = @import("std");

pub fn allocates() bool {
    const block = std.c.malloc(1) orelse return false;
    std.c.free(block);
    return true;
}

test "calls libc" {
    try std.testing.expect(allocates());
}
