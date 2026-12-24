#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Flag,
    List,
    Text,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AttrSpec {
    pub kind: Kind,
    pub name: &'static str,
    pub required: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TagSpec {
    pub attrs: &'static [AttrSpec],
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FamilyTools {
    pub format: &'static [&'static str],
    pub id: &'static str,
    pub lint: &'static [&'static str],
    pub typecheck: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Overlap {
    pub class: &'static str,
    pub concern: &'static str,
    pub family: &'static str,
    pub tools: [(&'static str, &'static str); 2],
}
