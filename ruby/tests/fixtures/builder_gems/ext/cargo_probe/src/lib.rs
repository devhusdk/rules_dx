use std::ffi::{c_char, c_int};

type Value = usize;

unsafe extern "C" {
    fn rb_define_module(name: *const c_char) -> Value;
    fn rb_define_singleton_method(
        object: Value,
        name: *const c_char,
        function: extern "C" fn(Value) -> Value,
        arity: c_int,
    );
    fn rb_utf8_str_new_cstr(text: *const c_char) -> Value;
}

extern "C" fn builder(_module: Value) -> Value {
    // SAFETY: the literal is NUL terminated and Ruby copies it.
    unsafe { rb_utf8_str_new_cstr(c"cargo".as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Init_cargo_probe() {
    // SAFETY: Ruby calls this while it loads the extension, with its lock held.
    let module = unsafe { rb_define_module(c"CargoProbe".as_ptr()) };
    // SAFETY: the module is live and the function takes the receiver alone, as arity 0 says.
    unsafe { rb_define_singleton_method(module, c"builder".as_ptr(), builder, 0) };
}
