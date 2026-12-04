use super::*;
use std::sync::{Mutex, PoisonError};
use std::thread::{self, ThreadId};

pub(in super) const NOTEBOOK_DIRTY: &str = "{\n  \"cells\": [\n    {\n      \"cell_type\": \"markdown\",\n      \"metadata\": {},\n      \"source\": [\"# Title\"]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": 7,\n      \"metadata\": {\"tags\": [\"keep\"]},\n      \"outputs\": [{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\\n\"]}],\n      \"source\": [\n        \"import os\\n\",\n        \"print('hi')\"\n      ]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": null,\n      \"metadata\": {},\n      \"outputs\": [],\n      \"source\": [\"x   =   1\"]\n    }\n  ],\n  \"metadata\": {\"language_info\": {\"name\": \"python\"}},\n  \"nbformat\": 4,\n  \"nbformat_minor\": 5\n}\n";

pub(in super) fn oversized_selection(count: usize) -> BTreeMap<String, String> {
    padded_selection(count, 96)
}

pub(in super) fn padded_selection(count: usize, pad: usize) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for index in 0..count {
        let name = format!("notes-{index:04}-{}.txt", "n".repeat(pad));
        let body = if index.is_multiple_of(2) {
            KEEP_SORTED_DIRTY
        } else {
            KEEP_SORTED_CLEAN
        };
        drop(files.insert(name, body.to_owned()));
    }
    files
}

pub(in super) struct SpawnCount(Mutex<Vec<(ThreadId, usize)>>);

impl SpawnCount {
    pub(in super) fn bump(&self) -> usize {
        self.with(|count| {
            let before = *count;
            *count = before.saturating_add(1);
            before
        })
    }

    pub(in super) fn get(&self) -> usize {
        self.with(|count| *count)
    }

    pub(in super) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub(in super) fn reset(&self) {
        self.with(|count| *count = 0);
    }

    fn with<T>(&self, act: impl FnOnce(&mut usize) -> T) -> T {
        let me = thread::current().id();
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = all.iter().position(|&(id, _)| id == me).map_or_else(
            || {
                all.push((me, 0));
                all.len().saturating_sub(1)
            },
            |at| at,
        );
        act(&mut all[at].1)
    }
}

pub(in super) fn assert_within_budget(argv: &[OsString]) {
    let budget = commands::argv_budget(&argv[0]);
    let (bytes, units) = commands::argv_cost(argv);
    assert!(bytes <= budget, "spawn carries {bytes} argv bytes");
    assert!(units <= budget, "spawn carries {units} argv units");
}

pub(in super) fn notebook_backend() -> RealBackend {
    backend_for("ruff", plain_tool(), ruff_notebook_behavior)
}
