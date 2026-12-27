use documentation_ir::proto::{Param, Returns, SymbolKind};

#[derive(Clone, Debug, Default)]
pub(crate) struct Item {
    pub display: Option<String>,
    pub doc: String,
    pub kind: SymbolKind,
    pub line: u64,
    pub params: Vec<Param>,
    pub path: Vec<String>,
    pub returns: Option<Returns>,
    pub signature: String,
}

pub(crate) fn child(path: &[String], name: &str) -> Vec<String> {
    path.iter()
        .cloned()
        .chain(std::iter::once(name.to_owned()))
        .collect()
}

pub(crate) fn returns(text: &str) -> Option<Returns> {
    Some(Returns {
        r#type: text.to_owned(),
        doc: String::new(),
    })
}
