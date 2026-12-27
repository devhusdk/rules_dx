#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShfmtStyle {
    pub minify: bool,
    pub simplify: bool,
}

#[derive(Clone, Copy)]
enum Applies {
    Always,
    Never,
    Sometimes,
}

#[must_use]
pub fn shfmt_styles(editorconfig: &str) -> Vec<ShfmtStyle> {
    let mut styles = vec![ShfmtStyle::default()];
    let mut applies = Applies::Never;
    let mut section = Vec::new();
    for line in editorconfig.lines() {
        let line = without_comment(line);
        if line.starts_with('[') {
            styles = after_section(styles, applies, &section);
            section.clear();
            applies = if line == "[*]" {
                Applies::Always
            } else {
                Applies::Sometimes
            };
        } else if let Some((key, value)) = line.split_once(['=', ':']) {
            let key = key.trim().to_ascii_lowercase();
            if matches!(key.as_str(), "minify" | "simplify") {
                section.push((key == "minify", value.trim() == "true"));
            }
        }
    }
    let mut styles = after_section(styles, applies, &section);
    for style in &mut styles {
        style.simplify |= style.minify;
    }
    styles
}

fn without_comment(line: &str) -> &str {
    let line = line.trim();
    if line.starts_with(['#', ';']) {
        return "";
    }
    let end = [" #", " ;", "\t#", "\t;"]
        .iter()
        .filter_map(|mark| line.find(mark))
        .min()
        .unwrap_or(line.len());
    line.get(..end).unwrap_or_default().trim()
}

fn after_section(
    before: Vec<ShfmtStyle>,
    applies: Applies,
    section: &[(bool, bool)],
) -> Vec<ShfmtStyle> {
    let changed = before.iter().map(|style| {
        section.iter().fold(*style, |style, (minify, on)| {
            if *minify {
                ShfmtStyle {
                    minify: *on,
                    ..style
                }
            } else {
                ShfmtStyle {
                    simplify: *on,
                    ..style
                }
            }
        })
    });
    let candidates: Vec<ShfmtStyle> = match applies {
        Applies::Always => changed.collect(),
        Applies::Never => return before,
        Applies::Sometimes => before.iter().copied().chain(changed).collect(),
    };
    let mut styles = Vec::new();
    for style in candidates {
        if !styles.contains(&style) {
            styles.push(style);
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use super::{ShfmtStyle, shfmt_styles};

    const PLAIN: ShfmtStyle = ShfmtStyle {
        minify: false,
        simplify: false,
    };
    const SIMPLIFY: ShfmtStyle = ShfmtStyle {
        minify: false,
        simplify: true,
    };
    const MINIFY: ShfmtStyle = ShfmtStyle {
        minify: true,
        simplify: true,
    };

    #[test]
    fn the_styles_are_all_that_the_sections_can_give_a_file() {
        for (config, expected) in [
            ("", [PLAIN].as_slice()),
            ("root = true\nminify = true\n", &[PLAIN]),
            ("[*]\nindent_size = 2\n", &[PLAIN]),
            ("[*]\nsimplify = true\n", &[SIMPLIFY]),
            ("[*]\r\nMinify=true\r\n", &[MINIFY]),
            (" [*] # all\n minify : true ; yes\n", &[MINIFY]),
            ("[*]\n# minify = true\n; simplify = true\n", &[PLAIN]),
            ("[*]\nminify = \"true\"\n", &[PLAIN]),
            ("[*]\nminify = true\nminify = false\n", &[PLAIN]),
            ("[*]\nminify = true\n[*]\nminify = unset\n", &[PLAIN]),
            ("[*.sh]\nsimplify = true\n", &[PLAIN, SIMPLIFY]),
            (
                "[*]\nminify = true\n[old/**]\nminify = false\n",
                &[MINIFY, PLAIN],
            ),
            (
                "[[shell]]\nminify = true\n[*]\nindent_size = 2\n",
                &[PLAIN, MINIFY],
            ),
        ] {
            assert_eq!(shfmt_styles(config), expected, "{config}");
        }
    }
}
