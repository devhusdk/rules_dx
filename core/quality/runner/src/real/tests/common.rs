use super::*;
use std::sync::{Mutex, PoisonError};
use std::thread::{self, ThreadId};

pub(super) const NOTEBOOK_DIRTY: &str = "{\n  \"cells\": [\n    {\n      \"cell_type\": \"markdown\",\n      \"metadata\": {},\n      \"source\": [\"# Title\"]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": 7,\n      \"metadata\": {\"tags\": [\"keep\"]},\n      \"outputs\": [{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\\n\"]}],\n      \"source\": [\n        \"import os\\n\",\n        \"print('hi')\"\n      ]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": null,\n      \"metadata\": {},\n      \"outputs\": [],\n      \"source\": [\"x   =   1\"]\n    }\n  ],\n  \"metadata\": {\"language_info\": {\"name\": \"python\"}},\n  \"nbformat\": 4,\n  \"nbformat_minor\": 5\n}\n";

pub(super) struct PerThread<T>(Mutex<Vec<(ThreadId, T)>>);

pub(super) type SpawnCount = PerThread<usize>;

pub(super) type SpawnLog = PerThread<Vec<Vec<String>>>;

impl<T: Default> PerThread<T> {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub(super) fn reset(&self) {
        self.with(|value| *value = T::default());
    }

    fn with<R>(&self, act: impl FnOnce(&mut T) -> R) -> R {
        let me = thread::current().id();
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = all.iter().position(|(id, _)| *id == me).unwrap_or_else(|| {
            all.push((me, T::default()));
            all.len().saturating_sub(1)
        });
        act(&mut all[at].1)
    }
}

impl SpawnCount {
    pub(super) fn bump(&self) -> usize {
        self.with(|count| {
            let before = *count;
            *count = before.saturating_add(1);
            before
        })
    }

    pub(super) fn get(&self) -> usize {
        self.with(|count| *count)
    }
}

impl SpawnLog {
    pub(super) fn record(&self, files: &[PathBuf]) {
        let names = files
            .iter()
            .map(|file| {
                file.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        self.with(|spawns| spawns.push(names));
    }

    pub(super) fn spawns(&self) -> Vec<Vec<String>> {
        self.with(|spawns| spawns.clone())
    }
}

pub(super) fn oversized_selection(count: usize) -> BTreeMap<String, String> {
    padded_selection(count, 96)
}

pub(super) fn padded_selection(count: usize, pad: usize) -> BTreeMap<String, String> {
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

pub(super) fn assert_within_budget(argv: &[OsString]) {
    let budget = commands::argv_budget(&argv[0]);
    let (bytes, units) = commands::argv_cost(argv);
    assert!(bytes <= budget, "spawn carries {bytes} argv bytes");
    assert!(units <= budget, "spawn carries {units} argv units");
}

pub(super) fn notebook_backend() -> RealBackend {
    backend_for("ruff", plain_tool(), ruff_notebook_behavior)
}
