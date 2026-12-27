//! Text of the sources that the library embeds.

/// The Zig source.
pub const part = @embedFile("embedded_part.zig");

/// The C source.
pub const table = @embedFile("embedded_table.c");

test "embeds the sources" {
    try @import("std").testing.expect(part.len > 0 and table.len > 0);
}
