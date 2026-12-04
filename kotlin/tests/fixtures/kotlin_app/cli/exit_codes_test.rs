//! Kotlin app exit code tests.

#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{Cli, stderr, stdout};

    const RANGE: &str = "score must be a whole number from 0 to 100";

    fn grades() -> Cli {
        Cli::new("grades", "GRADES")
    }

    #[test]
    fn unknown_command_exits_2() {
        grades().assert_usage_exits_2(&["sell"]);
    }

    #[test]
    fn unknown_student_exits_4() {
        grades().assert_fails(&["show", "zed"], 4, "no student zed");
    }

    #[test]
    fn missing_file_exits_3() {
        grades().assert_fails(
            &["--file", "absent.json", "list"],
            3,
            "cannot read grade file",
        );
    }

    #[test]
    fn malformed_files_exit_3_with_their_reason() {
        grades().assert_malformed_files(&[
            ("GRADES_ABOVE_MAX", RANGE),
            ("GRADES_NEGATIVE", RANGE),
            ("GRADES_WRONG_TYPE", "score must be a number"),
            ("GRADES_EMPTY", "scores must not be empty"),
            ("GRADES_NOT_ARRAY", "grade file must hold an array"),
            ("GRADES_NOT_JSON", "grade file is not valid JSON"),
        ]);
    }

    #[test]
    fn bundled_grades_are_found_from_any_directory() {
        let run = grades().run(&["ranks"], None);
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "1 cy 96.7 A\n2 ada 91.7 A\n3 bo 72.3 C\n");
    }

    #[test]
    fn relative_file_resolves_against_the_invoking_directory() {
        let run = grades().run_beside("GRADES_JSON", &["--file", "grades.json", "letters"]);
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "A cy ada\nC bo\n");
    }
}
