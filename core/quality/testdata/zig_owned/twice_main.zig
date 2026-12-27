extern fn twice(value: c_uint) c_uint;

pub fn main() void {
    if (twice(2) != 4) @panic("twice");
}
