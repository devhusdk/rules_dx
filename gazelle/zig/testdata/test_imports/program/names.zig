const lines = @import("lines");
const text = @embedFile("names.txt");

pub fn count() usize {
    return lines.two() + text.len;
}
