use super::footprint::{descendant_bytes, parse_vm_swap};
use std::fs;

#[test]
fn a_huge_vm_swap_saturates_instead_of_overflowing() {
    assert_eq!(
        parse_vm_swap("VmSwap:\t18446744073709551615 kB\n"),
        Some(u64::MAX)
    );
}

#[test]
fn a_server_footprint_counts_every_process_below_it() {
    let scratch = dx_test_scratch::tempdir("dx-wt-tree-");
    let root = scratch.path();
    let process = |pid: u32, tasks: &[(u32, &str)], status: &str| {
        for &(tid, children) in tasks {
            let task = root.join(format!("{pid}/task/{tid}"));
            fs::create_dir_all(&task).expect("task");
            fs::write(task.join("children"), children).expect("children");
        }
        fs::create_dir_all(root.join(pid.to_string())).expect("pid");
        fs::write(root.join(format!("{pid}/status")), status).expect("status");
    };
    process(
        10,
        &[(10, ""), (11, "20 "), (12, "21")],
        "VmRSS:\t9999 kB\n",
    );
    process(20, &[(20, "30")], "VmRSS:\t100 kB\nVmSwap:\t10 kB\n");
    process(21, &[(21, "")], "VmRSS:\t200 kB\n");
    process(30, &[(30, "")], "VmRSS:\t1 kB\nVmSwap:\t2 kB\n");
    assert_eq!(descendant_bytes(root, 10), 313 * 1024);
    assert_eq!(descendant_bytes(root, 21), 0);
    assert_eq!(descendant_bytes(root, 99), 0);
}

#[test]
fn vm_swap_is_read_in_bytes() {
    let status = "Name:\tjava\nVmRSS:\t  2048 kB\nVmSwap:\t   512 kB\nThreads:\t9\n";
    assert_eq!(parse_vm_swap(status), Some(512 * 1024));
    assert_eq!(parse_vm_swap("VmSwap:\t0 kB\n"), Some(0));
    assert_eq!(parse_vm_swap("Name:\tjava\n"), None);
}
