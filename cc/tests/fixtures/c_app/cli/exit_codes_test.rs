//! The crate.
#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{Cli, stderr, stdout};

    fn stock(scratch: &dx_test_scratch::TempDir) -> Cli {
        Cli::new("stock", "STOCK").in_dir(scratch.path())
    }

    fn scratch() -> dx_test_scratch::TempDir {
        dx_test_scratch::scratch("c-app-exit").unwrap()
    }

    #[test]
    fn unknown_command_exits_2() {
        stock(&scratch()).assert_usage_exits_2(&["sell"]);
    }

    #[test]
    fn unknown_item_exits_4() {
        stock(&scratch()).assert_fails(&["get", "rivet"], 4, "no item rivet");
    }

    #[test]
    fn missing_stock_file_exits_3() {
        stock(&scratch()).assert_fails(
            &["--file", "absent.json", "list"],
            3,
            "cannot read stock file",
        );
    }

    #[test]
    fn malformed_stock_file_exits_3() {
        stock(&scratch())
            .assert_malformed_files(&[("STOCK_WRONG_TYPE", "stock item is malformed")]);
    }

    #[test]
    fn packaged_stock_is_found_from_any_directory() {
        let run = stock(&scratch()).run(&["total"], None);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "total 6600\n");
    }

    #[test]
    fn relative_file_resolves_against_the_invoking_directory() {
        let run = stock(&scratch()).run_beside("STOCK_JSON", &["--file", "stock.json", "total"]);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "total 6600\n");
    }
}
