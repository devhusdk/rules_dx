use core::fmt::Write as _;

use crate::settings_table_gen::TAGS;

#[inline]
#[must_use]
pub fn reference() -> String {
    let mut page = String::new();
    for tag in TAGS {
        let _head = write!(
            page,
            "### dx.{}\n\n{}\n\n| Attribute | Value | Meaning |\n| --- | --- | --- |\n",
            tag.name, tag.doc
        );
        for attr in tag.attrs {
            let required = if attr.required { " Required." } else { "" };
            let _row = writeln!(
                page,
                "| `{}` | {} | {}{required} |",
                attr.name, attr.wanted, attr.doc
            );
        }
        page.push('\n');
    }
    page
}
