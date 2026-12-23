use prost::{Message, Oneof};

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Digest {
    #[prost(string, tag = "1")]
    pub(crate) hash: String,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Directory {
    #[prost(string, tag = "1")]
    pub(crate) path: String,
    #[prost(message, repeated, tag = "2")]
    pub(crate) files: Vec<File>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Duration {
    #[prost(uint64, tag = "1")]
    pub(crate) seconds: u64,
    #[prost(uint64, tag = "2")]
    pub(crate) nanos: u64,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Entry {
    #[prost(uint64, tag = "1")]
    pub(crate) id: u64,
    #[prost(oneof = "Kind", tags = "3, 4, 5, 6, 7, 10")]
    pub(crate) kind: Option<Kind>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct EnvironmentVariable {
    #[prost(string, tag = "1")]
    pub(crate) name: String,
    #[prost(string, tag = "2")]
    pub(crate) value: String,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct File {
    #[prost(string, tag = "1")]
    pub(crate) path: String,
    #[prost(message, optional, tag = "2")]
    pub(crate) digest: Option<Digest>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct InputSet {
    #[prost(uint64, repeated, tag = "4")]
    pub(crate) transitive: Vec<u64>,
    #[prost(uint64, repeated, tag = "5")]
    pub(crate) direct: Vec<u64>,
}

#[derive(Clone, PartialEq, Oneof)]
pub(crate) enum Kind {
    #[prost(message, tag = "3")]
    File(File),
    #[prost(message, tag = "4")]
    Directory(Directory),
    #[prost(message, tag = "5")]
    Symlink(Symlink),
    #[prost(message, tag = "6")]
    InputSet(InputSet),
    #[prost(message, tag = "7")]
    Spawn(Spawn),
    #[prost(message, tag = "10")]
    Runfiles(Runfiles),
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Metrics {
    #[prost(message, optional, tag = "1")]
    pub(crate) total_time: Option<Duration>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Output {
    #[prost(uint64, optional, tag = "5")]
    pub(crate) id: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Runfiles {
    #[prost(string, tag = "1")]
    pub(crate) path: String,
    #[prost(uint64, tag = "2")]
    pub(crate) set: u64,
    #[prost(message, optional, tag = "6")]
    pub(crate) repo_mapping: Option<File>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Spawn {
    #[prost(string, repeated, tag = "1")]
    pub(crate) args: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub(crate) env: Vec<EnvironmentVariable>,
    #[prost(uint64, tag = "4")]
    pub(crate) input_set: u64,
    #[prost(uint64, tag = "5")]
    pub(crate) tool_set: u64,
    #[prost(message, repeated, tag = "6")]
    pub(crate) outputs: Vec<Output>,
    #[prost(string, tag = "7")]
    pub(crate) label: String,
    #[prost(string, tag = "8")]
    pub(crate) mnemonic: String,
    #[prost(string, tag = "11")]
    pub(crate) runner: String,
    #[prost(bool, tag = "12")]
    pub(crate) cache_hit: bool,
    #[prost(bool, tag = "15")]
    pub(crate) remote_cacheable: bool,
    #[prost(message, optional, tag = "16")]
    pub(crate) digest: Option<Digest>,
    #[prost(message, optional, tag = "18")]
    pub(crate) metrics: Option<Metrics>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Symlink {
    #[prost(string, tag = "1")]
    pub(crate) path: String,
    #[prost(string, tag = "2")]
    pub(crate) target: String,
}
