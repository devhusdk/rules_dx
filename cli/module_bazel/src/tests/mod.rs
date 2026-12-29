mod build_edits;
mod extensions;
mod flow_reads;
mod hubs;
mod ignored;
mod includes;
mod inserts;
mod overrides;
mod queries;
mod release;
mod values;
mod version_edits;

use crate::Arg;
use crate::ModuleFile;
use crate::NewTag;

pub(super) fn parse(source: &str) -> ModuleFile {
    ModuleFile::parse(source).expect("parses")
}

pub(super) fn tag(name: &str, key: &str, value: &str) -> NewTag {
    NewTag {
        name: name.to_owned(),
        args: vec![(key.to_owned(), Arg::Str(value.to_owned()))],
    }
}
