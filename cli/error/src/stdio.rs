use core::fmt;
use std::io::{self, Write};

#[inline]
pub fn write_line(out: &mut dyn Write, args: fmt::Arguments<'_>) -> io::Result<()> {
    match out.write_fmt(args).and_then(|()| out.write_all(b"\n")) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

#[inline]
pub fn eprint_line(args: fmt::Arguments<'_>) {
    match write_line(&mut io::stderr().lock(), args) {
        Ok(()) | Err(_) => {}
    }
}

#[must_use]
#[inline]
pub fn counted<N>(count: N, one: &str, many: &str) -> String
where
    N: Copy + fmt::Display + PartialEq + From<u8>,
{
    if count == N::from(1u8) {
        format!("{count} {one}")
    } else {
        format!("{count} {many}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Failing(io::ErrorKind);

    impl Write for Failing {
        fn by_ref(&mut self) -> &mut Self {
            self
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
    }

    #[test]
    fn write_line_appends_a_newline() {
        let mut out = Vec::new();
        write_line(&mut out, format_args!("dx {}", 1i32)).expect("write");
        assert_eq!(out, b"dx 1\n");
    }

    #[test]
    fn write_line_treats_a_closed_pipe_as_success() {
        write_line(&mut Failing(io::ErrorKind::BrokenPipe), format_args!("dx"))
            .expect("broken pipe is success");
    }

    #[test]
    fn write_line_reports_other_errors() {
        let error = write_line(
            &mut Failing(io::ErrorKind::PermissionDenied),
            format_args!("dx"),
        )
        .expect_err("permission denied");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn counted_names_one_in_the_singular_and_any_other_count_in_the_plural() {
        let got = [
            counted(0usize, "entry", "entries"),
            counted(1usize, "entry", "entries"),
            counted(2usize, "entry", "entries"),
            counted(1usize, "process is", "processes are"),
            counted(12usize, "secret finding", "secret findings"),
            counted(1u64, "action", "actions"),
            counted(10u64, "action", "actions"),
        ];
        assert_eq!(
            got,
            [
                "0 entries",
                "1 entry",
                "2 entries",
                "1 process is",
                "12 secret findings",
                "1 action",
                "10 actions",
            ]
        );
    }
}
