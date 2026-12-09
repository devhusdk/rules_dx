use similar::{Algorithm, DiffOp, capture_diff_slices};

/// Labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Labels<'a> {
    /// Base.
    pub base: &'a str,
    /// Ours.
    pub ours: &'a str,
    /// Theirs.
    pub theirs: &'a str,
}

impl Default for Labels<'_> {
    #[inline]
    fn default() -> Self {
        Self {
            base: "base",
            ours: "ours",
            theirs: "theirs",
        }
    }
}

/// Merge3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merge3 {
    /// Conflicts.
    Conflicts {
        /// Number of conflicting hunks.
        hunks: usize,
        /// Text concerned.
        text: String,
    },
    /// Merged.
    Merged(String),
}

/// Merge3.
#[must_use]
#[inline]
pub fn merge3(ancestor: &str, ours: &str, theirs: &str, labels: Labels<'_>) -> Merge3 {
    let base: Vec<&str> = ancestor.split_inclusive('\n').collect();
    let our: Vec<&str> = ours.split_inclusive('\n').collect();
    let their: Vec<&str> = theirs.split_inclusive('\n').collect();
    let to_ours = matches(&base, &our);
    let to_theirs = matches(&base, &their);
    let eol = crate::block::eol(ours);

    let mut out = String::with_capacity(ours.len().max(theirs.len()));
    let mut hunks = 0usize;
    let (mut i, mut ours_at, mut theirs_at) = (0usize, 0usize, 0usize);
    loop {
        let synced =
            to_ours.get(i) == Some(&Some(ours_at)) && to_theirs.get(i) == Some(&Some(theirs_at));
        if let (true, Some(line)) = (synced, base.get(i)) {
            out.push_str(line);
            (i, ours_at, theirs_at) = (i + 1usize, ours_at + 1usize, theirs_at + 1usize);
            continue;
        }
        if i >= base.len() && ours_at >= our.len() && theirs_at >= their.len() {
            break;
        }
        let next = (i..base.len())
            .find_map(|key| Some((key, (*to_ours.get(key)?)?, (*to_theirs.get(key)?)?)));
        let (common, oe, te) = next.unwrap_or((base.len(), our.len(), their.len()));
        let ancestor_block = lines(&base, i, common);
        let x = lines(&our, ours_at, oe);
        let y = lines(&their, theirs_at, te);
        if x == ancestor_block {
            for item in y {
                out.push_str(item);
            }
        } else if y == ancestor_block || x == y {
            for item in x {
                out.push_str(item);
            }
        } else {
            hunks += 1usize;
            marker(&mut out, "<<<<<<<", labels.ours, eol);
            side(&mut out, x, eol);
            marker(&mut out, "|||||||", labels.base, eol);
            side(&mut out, ancestor_block, eol);
            out.push_str("=======");
            out.push_str(eol);
            side(&mut out, y, eol);
            marker(&mut out, ">>>>>>>", labels.theirs, eol);
        }
        (i, ours_at, theirs_at) = (common.max(i), oe.max(ours_at), te.max(theirs_at));
    }

    if hunks == 0 {
        Merge3::Merged(out)
    } else {
        Merge3::Conflicts { hunks, text: out }
    }
}

/// Writes a conflict marker line.
fn marker(out: &mut String, sign: &str, label: &str, eol: &str) {
    out.push_str(sign);
    if !label.is_empty() {
        out.push(' ');
        out.push_str(label);
    }
    out.push_str(eol);
}

/// Maps each old line to its matching new line.
fn matches(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    let mut map = vec![None; old.len()];
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        if let DiffOp::Equal {
            old_index,
            new_index,
            len,
        } = op
        {
            for n in 0usize..len {
                if let Some(slot) = map.get_mut(old_index + n) {
                    *slot = Some(new_index + n);
                }
            }
        }
    }
    map
}

/// Lines from `from` to `to`, or empty.
fn lines<'s, 'a>(all: &'s [&'a str], from: usize, to: usize) -> &'s [&'a str] {
    all.get(from..to).unwrap_or(&[])
}

/// Writes one side of a conflict, ending the last line.
fn side(out: &mut String, lines: &[&str], eol: &str) {
    for item in lines {
        out.push_str(item);
    }
    if lines.last().is_some_and(|line| !line.ends_with('\n')) {
        out.push_str(eol);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestor_equal_to_ours_returns_theirs() {
        let ancestor = "a\nb\n";
        let theirs = "a\n  b \t\nc";
        assert_eq!(
            run(ancestor, ancestor, theirs),
            Merge3::Merged(theirs.into())
        );
    }

    #[test]
    fn ancestor_equal_to_theirs_returns_ours() {
        let ancestor = "\u{feff}key:\tvalue  \nother\n";
        let ours = "\u{feff}key:\tchanged  \r\nother\nextra";
        assert_eq!(run(ancestor, ours, ancestor), Merge3::Merged(ours.into()));
    }

    #[test]
    fn crlf_conflict_markers_use_crlf() {
        let ancestor = "a\r\nb\r\n";
        let ours = "a\r\nx\r\n";
        let theirs = "a\r\ny\r\n";
        let text =
            "a\r\n<<<<<<< ours\r\nx\r\n||||||| base\r\nb\r\n=======\r\ny\r\n>>>>>>> theirs\r\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Conflicts {
                hunks: 1,
                text: text.into()
            }
        );
    }

    #[test]
    fn crlf_merges_and_stays_crlf() {
        let ancestor = "a\r\nb\r\nc\r\nd\r\n";
        let ours = "A\r\nb\r\nc\r\nd\r\n";
        let theirs = "a\r\nb\r\nc\r\nD\r\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Merged("A\r\nb\r\nc\r\nD\r\n".into())
        );
    }

    #[test]
    fn edits_that_do_not_overlap_merge() {
        let ancestor = "a\nb\nc\nd\ne\n";
        let ours = "A\nb\nc\nd\ne\n";
        let theirs = "a\nb\nc\nd\nE\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Merged("A\nb\nc\nd\nE\n".into())
        );
    }

    #[test]
    fn empty_ancestor() {
        assert_eq!(run("", "a\n", ""), Merge3::Merged("a\n".into()));
        assert_eq!(run("", "a\n", "a\n"), Merge3::Merged("a\n".into()));
        assert_eq!(
            run("", "a\n", "b\n"),
            Merge3::Conflicts {
                hunks: 1,
                text: "<<<<<<< ours\na\n||||||| base\n=======\nb\n>>>>>>> theirs\n".into()
            }
        );
        assert_eq!(run("", "", ""), Merge3::Merged(String::new()));
    }

    #[test]
    fn insertions_on_both_sides_merge() {
        let ancestor = "a\nb\nc\n";
        let ours = "a\nx\nb\nc\n";
        let theirs = "a\nb\nc\ny\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Merged("a\nx\nb\nc\ny\n".into())
        );
    }

    #[test]
    fn labels_name_the_sides() {
        let labels = Labels {
            base: "old base 1234",
            ours: "your file",
            theirs: "new base",
        };
        let Merge3::Conflicts {
            text,
            hunks: _hunks,
        } = merge3("a\n", "b\n", "c\n", labels)
        else {
            panic!("expected a conflict");
        };
        assert_eq!(
            text,
            "<<<<<<< your file\nb\n||||||| old base 1234\na\n=======\nc\n>>>>>>> new base\n"
        );
    }

    #[test]
    fn last_line_without_eol_in_conflict() {
        let ancestor = "a\nb";
        let ours = "a\nx";
        let theirs = "a\ny";
        let text = "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Conflicts {
                hunks: 1,
                text: text.into()
            }
        );
    }

    #[test]
    fn overlapping_edits_conflict() {
        let ancestor = "a\nb\nc\n";
        let ours = "a\nB1\nc\n";
        let theirs = "a\nB2\nc\n";
        let text = "a\n<<<<<<< ours\nB1\n||||||| base\nb\n=======\nB2\n>>>>>>> theirs\nc\n";
        assert_eq!(
            run(ancestor, ours, theirs),
            Merge3::Conflicts {
                hunks: 1,
                text: text.into()
            }
        );
    }

    fn run(ancestor: &str, ours: &str, theirs: &str) -> Merge3 {
        merge3(ancestor, ours, theirs, Labels::default())
    }

    #[test]
    fn same_edit_on_both_sides_is_taken_once() {
        let ancestor = "a\nb\nc\n";
        let ours = "a\nB\nc\n";
        assert_eq!(run(ancestor, ours, ours), Merge3::Merged(ours.into()));
    }

    #[test]
    fn two_separate_conflicts_count_as_two_hunks() {
        let ancestor = "a\nb\nc\nd\ne\n";
        let ours = "A1\nb\nc\nd\nE1\n";
        let theirs = "A2\nb\nc\nd\nE2\n";
        let Merge3::Conflicts { hunks, text: _text } = run(ancestor, ours, theirs) else {
            panic!("expected conflicts");
        };
        assert_eq!(hunks, 2);
    }
}
