const mylib = @import("mylib");

pub fn four() u32 {
    return mylib.twice(2);
}
