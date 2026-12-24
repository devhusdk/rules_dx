use dx_module_bazel::{Arg, NewTag};

pub(super) fn string(value: &str) -> Arg {
    Arg::Str(value.to_owned())
}

pub(super) fn tag(name: &str, args: Vec<(&str, Arg)>) -> NewTag {
    NewTag {
        name: name.to_owned(),
        args: args
            .into_iter()
            .map(|(key, arg)| (key.to_owned(), arg))
            .collect(),
    }
}
