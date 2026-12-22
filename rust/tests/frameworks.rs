use core::ffi::c_void;
use core::ptr;

unsafe extern "C" {
    fn SecCopyErrorMessageString(status: i32, reserved: *mut c_void) -> *const c_void;
    fn CFStringGetLength(string: *const c_void) -> isize;
    fn CFRelease(object: *const c_void);
}

#[unsafe(no_mangle)]
pub extern "C" fn two_frameworks_message_length() -> isize {
    // SAFETY: SecCopyErrorMessageString takes any status, and reserved is null as it requires.
    let message = unsafe { SecCopyErrorMessageString(0, ptr::null_mut()) };
    if message.is_null() {
        return 0;
    }
    // SAFETY: message is a CFString that this function owns.
    let length = unsafe { CFStringGetLength(message) };
    // SAFETY: message is owned here and not used again.
    unsafe { CFRelease(message) };
    length
}
