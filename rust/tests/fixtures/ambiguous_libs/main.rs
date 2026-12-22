use std::io::{self, Write as _};

// SAFETY: the declarations match the C definitions, which have no preconditions.
unsafe extern "C" {
    safe fn first_value() -> i32;
    safe fn second_value() -> i32;
}

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{} {}", first_value(), second_value())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_library_is_linked() {
        assert_eq!((first_value(), second_value()), (1i32, 2i32));
    }
}
