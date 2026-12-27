use crate::{asciidoc_links, rst_links};
use std::path::Path;

const PAGE_SUFFIX: &str = ".dx-links.html";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub column: u64,
    pub line: u64,
    pub target: String,
}

#[must_use]
pub fn lists_links(path: &str) -> bool {
    is_rst(path) || is_asciidoc(path)
}

#[must_use]
pub fn page_path(path: &str) -> String {
    format!("{path}{PAGE_SUFFIX}")
}

#[must_use]
pub fn links(path: &str, text: &str) -> Vec<Link> {
    if is_rst(path) {
        rst_links::links(text)
    } else if is_asciidoc(path) {
        asciidoc_links::links(path, text)
    } else {
        Vec::new()
    }
}

#[must_use]
pub fn page(path: &str, text: &str) -> String {
    links(path, text)
        .iter()
        .flat_map(|link| {
            [
                "<a href=\"".to_owned(),
                escaped(&link.target),
                "\"></a>\n".to_owned(),
            ]
        })
        .collect()
}

pub(crate) fn is_asciidoc(path: &str) -> bool {
    has_extension(path, &["adoc", "asciidoc", "asc"])
}

fn is_rst(path: &str) -> bool {
    has_extension(path, &["rst", "rest"])
}

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| extensions.contains(&ext))
}

fn escaped(target: &str) -> String {
    target
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn from_path(path: &str) -> String {
    if path.contains("://") {
        return path.to_owned();
    }
    path.replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F")
}

pub(crate) fn link_at(line: usize, column: usize, target: &str) -> Option<Link> {
    let target = target.trim();
    (!target.is_empty() && !target.starts_with('#')).then(|| Link {
        column: column as u64 + 1,
        line: line as u64 + 1,
        target: target.to_owned(),
    })
}

pub(crate) struct Text<'text> {
    first_line: usize,
    text: &'text str,
}

impl<'text> Text<'text> {
    pub(crate) const fn new(first_line: usize, text: &'text str) -> Self {
        Self { first_line, text }
    }

    pub(crate) fn rest(&self, at: usize) -> &'text str {
        self.text.get(at..).unwrap_or_default()
    }

    pub(crate) fn before(&self, at: usize) -> Option<char> {
        self.text.get(..at)?.chars().next_back()
    }

    pub(crate) fn link(&self, at: usize, target: &str) -> Option<Link> {
        let before = self.text.get(..at)?;
        let line = before.rsplit('\n').next().unwrap_or(before);
        let breaks = before.matches('\n').count();
        link_at(self.first_line + breaks, line.chars().count(), target)
    }

    pub(crate) fn starts_word(&self, at: usize) -> bool {
        self.rest(at).starts_with(|c: char| c.is_ascii_alphabetic())
            && !self.before(at).is_some_and(char::is_alphanumeric)
    }

    pub(crate) fn url(&self, at: usize) -> Option<&'text str> {
        let rest = self.rest(at);
        let (scheme, address) = rest.split_once("://")?;
        if !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        {
            return None;
        }
        let end = address
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '[' | '|'))
            .unwrap_or(address.len());
        let mut kept = address.get(..end)?;
        while let Some(last) = kept.chars().next_back() {
            let open = match last {
                ')' => '(',
                ']' => '[',
                '}' => '{',
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => last,
                _ => break,
            };
            if open != last && kept.matches(open).count() >= kept.matches(last).count() {
                break;
            }
            kept = kept.strip_suffix(last)?;
        }
        if kept.is_empty() {
            return None;
        }
        rest.get(..scheme.len() + "://".len() + kept.len())
    }

    pub(crate) fn step(&self, at: usize) -> usize {
        at + self.rest(at).chars().next().map_or(1, char::len_utf8)
    }
}

#[cfg(test)]
mod tests {
    use super::{Link, links, page};

    fn found(path: &str, text: &str) -> Vec<(u64, u64, String)> {
        links(path, text)
            .into_iter()
            .map(|link| (link.line, link.column, link.target))
            .collect()
    }

    fn at(line: u64, column: u64, target: &str) -> (u64, u64, String) {
        (line, column, target.to_owned())
    }

    fn targets(path: &str, text: &str) -> Vec<String> {
        links(path, text)
            .into_iter()
            .map(|Link { target, .. }| target)
            .collect()
    }

    #[test]
    fn rst_links_have_the_place_of_their_target() {
        let text = "Read `the guide <guide.rst>`_ and `more\n<sub/more.rst>`__.\n\n.. _named: named.rst\n.. __: other.rst\n__ third.rst\n\n.. |logo| image:: logo.png\n   :target: home.rst\n\n.. figure:: é/fig.png\n\n   See `x <caption.rst>`_ or https://example.com/a_(b).\n\n.. include:: part#1.txt\n";
        assert_eq!(
            found("a.rst", text),
            [
                at(1, 18, "guide.rst"),
                at(2, 2, "sub/more.rst"),
                at(4, 12, "named.rst"),
                at(5, 8, "other.rst"),
                at(6, 4, "third.rst"),
                at(8, 19, "logo.png"),
                at(9, 13, "home.rst"),
                at(11, 13, "é/fig.png"),
                at(13, 12, "caption.rst"),
                at(13, 30, "https://example.com/a_(b)"),
                at(15, 14, "part%231.txt"),
            ]
        );
    }

    #[test]
    fn rst_text_that_is_no_link_is_left_out() {
        for text in [
            "Shown::\n\n    `x <gone.rst>`_\n\n    .. image:: gone.png\n",
            "* Item::\n\n      `x <gone.rst>`_\n",
            ".. code-block:: rst\n\n   `x <gone.rst>`_\n",
            ".. A comment with `x <gone.rst>`_\n   and `y <gone.rst>`_\n",
            "..\n   `x <gone.rst>`_\n",
            "Write ```x <gone.rst>`_`` here.\n",
            "See :doc:`x <gone>` and `x <named_>`_ and `named`_.\n",
            ".. _here:\n\n.. _same: named_\n",
            "`Mail <me@example.com>`_ and `here <#here>`_\n",
            ".. include:: <isonum.txt>\n\n.. image:: gone.*\n",
            ">>> print('`x <gone.rst>`_')\n",
        ] {
            assert_eq!(targets("a.rst", text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn rst_goes_on_after_text_that_it_leaves_out() {
        let text = "* Item::\n\n      code\n\n  `a <a.rst>`_\n\n.. comment\n\n   more\n\n`b <b.rst>`_\n\nAn odd ` mark.\n\n.. note:: See `c <c.rst>`_.\n\n   And `d <d.rst>`_.\n\n.. _x:\n   e.rst\n";
        assert_eq!(
            targets("a.rst", text),
            ["a.rst", "b.rst", "c.rst", "d.rst", "e.rst"]
        );
    }

    #[test]
    fn asciidoc_links_have_the_place_of_their_target() {
        let text = "= Guide\n\nSee link:guide.pdf[the guide], xref:install.adoc#top[] and <<ops#run,Ops>>.\nAlso link:++a b.txt++[], https://example.com/x[site] and <https://example.com>.\n\nimage::logo.png[]\n:imagesdir: img\nAn image:icon.png[link=x] here.\n\n----\ninclude::../src/main.rs[tag=a]\n----\n";
        assert_eq!(
            found("a.adoc", text),
            [
                at(3, 10, "guide.pdf"),
                at(3, 37, "install.adoc"),
                at(3, 62, "ops"),
                at(4, 13, "a b.txt"),
                at(4, 26, "https://example.com/x"),
                at(4, 59, "https://example.com"),
                at(6, 8, "logo.png"),
                at(8, 10, "img/icon.png"),
                at(11, 10, "../src/main.rs"),
            ]
        );
    }

    #[test]
    fn asciidoc_text_that_is_no_link_is_left_out() {
        for text in [
            "----\nlink:gone.txt[]\n----\n",
            "[source,asciidoc]\nlink:gone.txt[]\n",
            "[source]\n--\nlink:gone.txt[]\n--\n",
            "////\ninclude::gone.adoc[]\n////\n",
            "// link:gone.txt[]\n",
            "  link:gone.txt[]\n",
            "Write \\link:gone.txt[] or +++link:gone.txt[]+++ or `+link:gone.txt[]+`.\n",
            "See <<here>>, xref:here[], xref:other:page.adoc[] and hyperlink:gone[].\n",
            "link:{url}/gone[] image:{dir}/gone.png[]\n",
            "include::partial$gone.adoc[]\n",
            "include::gone.adoc[opts=optional]\n",
            ":imagesdir: {root}/img\n\nimage::gone.png[]\n",
            "ifdef::env-github[]\n:imagesdir: img\nendif::[]\n\nimage::gone.png[]\n",
        ] {
            let page = format!("= Guide\n\n{text}");
            assert_eq!(targets("a.adoc", &page), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn asciidoc_goes_on_after_text_that_it_leaves_out() {
        let text = "Guide\n=====\n\n----\nx\n----\n\nlink:a.txt[]\n\nUsage\n-----\n\nlink:b.txt[]\n\n [literal\n text\n\n* item\n  * link:c.txt[]\n";
        assert_eq!(targets("a.adoc", text), ["a.txt", "b.txt", "c.txt"]);
    }

    #[test]
    fn an_asciidoc_part_has_only_the_links_that_do_not_depend_on_its_page() {
        let part = "== Part\n\nlink:x.pdf[] image:x.png[]\n\nhttps://example.com[site]\n\ninclude::code.rs[]\n";
        let checked = ["https://example.com", "code.rs"];
        assert_eq!(targets("a.adoc", part), checked);
        assert_eq!(
            targets("docs/modules/ROOT/pages/a.adoc", &format!("= A\n\n{part}")),
            checked
        );
        let after = "= A\n\ninclude::attributes.adoc[]\n\nimage::x.png[]\n";
        assert_eq!(targets("a.adoc", after), ["attributes.adoc"]);
    }

    #[test]
    fn the_page_has_one_link_on_each_line() {
        assert_eq!(
            page("a.rst", "`x <a.rst?b&c>`_ `y <d\"e.rst>`_\n"),
            "<a href=\"a.rst?b&amp;c\"></a>\n<a href=\"d&quot;e.rst\"></a>\n"
        );
    }
}
