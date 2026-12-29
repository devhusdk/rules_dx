#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Choice(&'static [&'static str]),
    Header,
    List,
    Paths,
    Percent,
    Targets,
    Text,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AttrSpec {
    pub doc: &'static str,
    pub kind: Kind,
    pub name: &'static str,
    pub required: bool,
    pub wanted: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TagSpec {
    pub attrs: &'static [AttrSpec],
    pub doc: &'static str,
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
