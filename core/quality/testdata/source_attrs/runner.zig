//! Runs every test of the build and stops at the first failure.

const builtin = @import("builtin");

/// Runs the tests.
pub fn main() !void {
    for (builtin.test_functions) |case| {
        try case.func();
    }
}
