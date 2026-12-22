use std::fs;
use std::io;
use std::path::Path;

#[must_use]
#[inline]
pub fn is_conflict_marker(line: &str) -> bool {
    ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
        .into_iter()
        .filter_map(|marker| line.strip_prefix(marker))
        .any(|rest| rest.is_empty() || rest.starts_with(' '))
}

#[must_use]
#[inline]
pub fn conflict_in(text: &str) -> Option<String> {
    text.lines()
        .zip(1_usize..)
        .find(|&(line, _)| is_conflict_marker(line) && !line.starts_with('='))
        .map(|(_, number)| {
            format!("merge conflict marker on line {number}; resolve the conflict first")
        })
}

#[inline]
pub fn read_to_string<P>(path: P) -> io::Result<String>
where
    P: AsRef<Path>,
{
    let text = fs::read_to_string(path)?;
    conflict_in(&text).map_or(Ok(text), |conflict| {
        Err(io::Error::new(io::ErrorKind::InvalidData, conflict))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_marker_counts() {
        for line in [
            "<<<<<<< HEAD",
            "<<<<<<<",
            "||||||| 1a2b3c4",
            "=======",
            ">>>>>>> branch",
        ] {
            assert!(is_conflict_marker(line), "{line}");
        }
        for line in [
            "",
            "======",
            "========",
            "<<<<<<<<",
            " =======",
            "= =======",
            "a >>>>>>> b",
        ] {
            assert!(!is_conflict_marker(line), "{line}");
        }
    }
}
