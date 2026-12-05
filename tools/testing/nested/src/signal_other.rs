pub const SIGTERM: i32 = 15;
pub const SIGKILL: i32 = 9;

pub fn send(_pid: u32, _sig: i32) -> bool {
    false
}

pub fn alive(_pid: u32) -> bool {
    false
}

pub fn suspend(_pid: u32) -> bool {
    false
}

pub fn resume(_pid: u32) -> bool {
    false
}
