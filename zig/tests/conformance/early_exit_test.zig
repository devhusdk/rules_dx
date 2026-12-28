const std = @import("std");

test "exits" {
    if (try std.testing.environ.contains(std.testing.allocator, "EXIT_EARLY")) std.process.exit(0);
}
