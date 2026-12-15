use alloc::rc::Rc;
use core::cell::OnceCell;
use std::io::Write;

use dx_plan::resolve::{BaselineStore, GraphLoader, ServedGraph, baseline_key};

pub(super) fn graph_key(key: &str) -> String {
    baseline_key(&[key, "rule-graph"])
}

pub(super) fn digest_key(key: &str) -> String {
    baseline_key(&[key, "rule-graph", "digest"])
}

pub(super) fn loader<S: BaselineStore + 'static>(
    store: Rc<S>,
    key: &str,
    failure: &Rc<OnceCell<String>>,
) -> GraphLoader {
    let (graph, failure) = (graph_key(key), Rc::clone(failure));
    Box::new(move || match store.load(&graph) {
        Ok(graph) => graph,
        Err(error) => {
            drop(failure.set(error.message().to_owned()));
            None
        }
    })
}

pub(super) fn save_served(
    store: &dyn BaselineStore,
    keys: &[String],
    served: Option<ServedGraph>,
    err: &mut dyn Write,
) {
    let (Some(served), Some(first)) = (served, keys.first()) else {
        return;
    };
    let saved = store.load(&digest_key(first)).ok().flatten();
    if served.unchanged && saved.is_some() {
        return;
    }
    let digest = dx_digest::blake3(&served.body);
    if saved.as_deref() == Some(digest.as_slice()) {
        return;
    }
    for key in keys {
        let written = store
            .save(&graph_key(key), &served.body)
            .and_then(|()| store.save(&digest_key(key), &digest));
        if let Err(error) = written {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: warning: affected: cannot save the rule graph: {}\n",
                    error.message()
                ),
            );
        }
    }
}
