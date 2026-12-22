use std::panic;

unsafe extern "C" {
    safe fn abort() -> !;
}

#[used]
#[unsafe(link_section = ".CRT$XCU")]
static BEFORE_MAIN: extern "C" fn() = abort_panics_through_the_c_runtime;

extern "C" fn abort_panics_through_the_c_runtime() {
    let report = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        report(info);
        abort();
    }));
}
