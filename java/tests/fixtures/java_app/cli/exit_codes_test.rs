//! The exit codes test crate.
#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{Cli, stderr, stdout};

    const RANGE: &str = "quantity must be a whole number from 0 to 1000000";

    fn invoice() -> Cli {
        Cli::new("invoice", "INVOICE")
    }

    #[test]
    fn unknown_command_exits_2() {
        invoice().assert_usage_exits_2(&["sell"]);
    }

    #[test]
    fn unknown_invoice_exits_4() {
        invoice().assert_fails(&["show", "INV-9"], 4, "no invoice INV-9");
    }

    #[test]
    fn missing_file_exits_3() {
        invoice().assert_fails(
            &["--file", "absent.json", "list"],
            3,
            "cannot read invoice file",
        );
    }

    #[test]
    fn malformed_files_exit_3_with_their_reason() {
        invoice().assert_malformed_files(&[
            ("INVOICE_NEGATIVE", RANGE),
            ("INVOICE_FRACTIONAL", RANGE),
            ("INVOICE_WRONG_TYPE", "quantity must be a number"),
            ("INVOICE_NOT_ARRAY", "invoice file must hold an array"),
            ("INVOICE_NOT_JSON", "invoice file is not valid JSON"),
        ]);
    }

    #[test]
    fn bundled_invoices_are_found_from_any_directory() {
        let run = invoice().run(&["total"], None);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "total 68.00\n");
    }

    #[test]
    fn relative_file_resolves_against_the_invoking_directory() {
        let run = invoice().run_beside("INVOICE_JSON", &["--file", "invoices.json", "customers"]);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "acme 57.00\nglobex 11.00\n");
    }
}
