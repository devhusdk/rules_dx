use alloc::collections::BTreeMap;

use crate::ModuleFile;
use crate::text::splice;
use crate::types::ModuleError;

const FIRST: [&str; 7] = ["name", "size", "timeout", "testonly", "src", "srcs", "out"];
const LAST: &str = "deps";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewAttribute {
    pub line: usize,
    pub name: String,
    pub text: String,
}

fn rank(name: &str) -> (usize, &str) {
    let at = FIRST.iter().position(|first| *first == name);
    let rest = FIRST.len() + usize::from(name == LAST);
    (at.unwrap_or(rest), name)
}

impl ModuleFile {
    #[inline]
    pub fn add_attributes(&self, added: &[NewAttribute]) -> Result<String, ModuleError> {
        let mut inserts: BTreeMap<usize, Vec<(&NewAttribute, bool)>> = BTreeMap::new();
        for attribute in added {
            let call = self
                .calls
                .iter()
                .find(|call| call.line == attribute.line)
                .ok_or_else(|| ModuleError::NoInsertPoint {
                    reason: format!("no rule starts at line {}", attribute.line),
                })?;
            let spans = || call.named.iter().zip(&call.named_spans);
            let next = spans().find(|((name, _), _)| rank(name) > rank(&attribute.name));
            let (at, is_last) = match next {
                Some((_, span)) => (span.start, false),
                None => spans()
                    .next_back()
                    .map(|(_, span)| (span.end, true))
                    .ok_or_else(|| ModuleError::NoInsertPoint {
                        reason: format!("the rule at line {} has no attributes", call.line),
                    })?,
            };
            inserts.entry(at).or_default().push((attribute, is_last));
        }
        let mut source = self.source().to_owned();
        let eol = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        for (at, mut attributes) in inserts.into_iter().rev() {
            attributes.sort_by_key(|&(attribute, _)| rank(&attribute.name));
            let text: String = attributes
                .into_iter()
                .map(|(attribute, is_last)| {
                    let written = format!("{} = {}", attribute.name, attribute.text);
                    if is_last {
                        format!(",{eol}    {written}")
                    } else {
                        format!("{written},{eol}    ")
                    }
                })
                .collect();
            source = splice(&source, at, &text)?;
        }
        Ok(source)
    }
}
