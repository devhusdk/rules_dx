use dx_apple_ops::util::{Runner as _, System};

#[test]
fn a_recorded_termination_is_kept_instead_of_ending_the_process() {
    dx_apple_ops::record_stops().expect("handlers");
    assert_eq!(System.stop_signal(), None);
    let own = i32::try_from(std::process::id()).expect("pid");
    dx_os_sys_core::process::signal(own, 15).expect("raise");
    while System.stop_signal() != Some(15) {
        std::thread::yield_now();
    }
}
