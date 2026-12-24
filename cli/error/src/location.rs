use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Location {
    file: Box<str>,
    line: Option<usize>,
}

impl Location {
    #[inline]
    #[must_use]
    pub fn file(&self) -> &str {
        &self.file
    }

    #[inline]
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    #[inline]
    #[must_use]
    pub fn new<F>(file: F) -> Self
    where
        F: Into<String>,
    {
        Self {
            file: file.into().into_boxed_str(),
            line: None,
        }
    }

    #[inline]
    #[must_use]
    pub fn under(self, prefix: &str) -> Self {
        if Path::new(self.file()).is_absolute() {
            return self;
        }
        Self {
            file: format!("{prefix}{}", self.file).into(),
            ..self
        }
    }

    #[inline]
    #[must_use]
    pub fn with_line(self, line: Option<usize>) -> Self {
        Self {
            line: line.filter(|line| *line > 0),
            ..self
        }
    }

    #[inline]
    #[must_use]
    pub fn within(workspace: &Path, path: &Path) -> Self {
        match path.strip_prefix(workspace) {
            Ok(rel) if !rel.as_os_str().is_empty() => {
                let parts: Vec<_> = rel
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect();
                Self::new(parts.join("/"))
            }
            _ => Self::new(path.to_string_lossy()),
        }
    }
}

#[inline]
#[must_use]
pub fn line_at(text: &str, offset: usize) -> usize {
    let end = offset.min(text.len());
    1 + text
        .as_bytes()
        .iter()
        .take(end)
        .filter(|byte| **byte == b'\n')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_the_workspace_becomes_relative_and_others_stay_whole() {
        let workspace = Path::new("work").join("space");
        let inside = workspace.join("app").join("BUILD.bazel");
        assert_eq!(
            Location::within(&workspace, &inside),
            Location::new("app/BUILD.bazel")
        );
        let outside = Path::new("elsewhere").join("BUILD.bazel");
        assert_eq!(
            Location::within(&workspace, &outside).file(),
            outside.to_str().unwrap()
        );
        assert_eq!(
            Location::within(&workspace, &workspace).file(),
            workspace.to_str().unwrap()
        );
    }

    #[test]
    fn line_at_counts_newlines_before_offset() {
        assert_eq!(line_at("a\nb\nc", 0), 1);
        assert_eq!(line_at("a\nb\nc", 2), 2);
        assert_eq!(line_at("a\nb\nc", 4), 3);
        assert_eq!(line_at("a", 99), 1);
    }

    #[test]
    fn under_moves_only_relative_files() {
        let place = Location::new("security.toml").with_line(Some(2));
        assert_eq!(
            place.under("app/"),
            Location::new("app/security.toml").with_line(Some(2))
        );
        let whole = std::env::temp_dir().join("security.toml");
        let outside = Location::new(whole.to_string_lossy());
        assert_eq!(outside.clone().under("app/"), outside);
    }

    #[test]
    fn line_zero_is_not_a_known_line() {
        let place = Location::new("security.toml");
        assert_eq!(place.clone().with_line(Some(3)).line(), Some(3));
        assert_eq!(place.clone().with_line(Some(0)), place);
    }
}
