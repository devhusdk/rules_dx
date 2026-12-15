use super::super::graph_store::{digest_key, graph_key, loader, save_served};
use alloc::rc::Rc;
use core::cell::{OnceCell, RefCell};
use dx_error::DxError;
use dx_plan::resolve::{BaselineStore, ServedGraph};
use std::collections::BTreeMap;

#[derive(Default)]
struct Counting {
    blobs: RefCell<BTreeMap<String, Vec<u8>>>,
    broken: bool,
    loads: RefCell<Vec<String>>,
    saves: RefCell<Vec<String>>,
}

impl BaselineStore for Counting {
    fn load(&self, key: &str) -> Result<Option<Vec<u8>>, DxError> {
        self.loads.borrow_mut().push(key.to_owned());
        if self.broken {
            return Err(DxError::infra("remote baseline: offline"));
        }
        Ok(self.blobs.borrow().get(key).cloned())
    }

    fn save(&self, key: &str, blob: &[u8]) -> Result<(), DxError> {
        self.saves.borrow_mut().push(key.to_owned());
        drop(
            self.blobs
                .borrow_mut()
                .insert(key.to_owned(), blob.to_vec()),
        );
        Ok(())
    }
}

fn served(body: &[u8], unchanged: bool) -> Option<ServedGraph> {
    Some(ServedGraph {
        body: Rc::from(body),
        unchanged,
    })
}

fn keys() -> Vec<String> {
    vec!["first".to_owned(), "second".to_owned()]
}

#[test]
fn the_loader_reads_the_graph_only_when_called_and_keeps_a_load_failure() {
    let store = Rc::new(Counting::default());
    drop(store.save(&graph_key("first"), b"graph"));
    let failure = Rc::new(OnceCell::new());
    let load = loader(Rc::clone(&store), "first", &failure);
    assert_eq!(*store.loads.borrow(), Vec::<String>::new());
    assert_eq!(load(), Some(b"graph".to_vec()));
    assert_eq!(*store.loads.borrow(), [graph_key("first")]);
    assert_eq!(failure.get(), None);

    let broken = Rc::new(Counting {
        broken: true,
        ..Counting::default()
    });
    assert_eq!(loader(broken, "first", &failure)(), None);
    assert_eq!(
        failure.get().map(String::as_str),
        Some("remote baseline: offline")
    );
}

#[test]
fn a_served_graph_is_saved_once_with_its_digest_and_not_again_while_unchanged() {
    let store = Counting::default();
    let mut err = Vec::new();
    let mut save = |graph: Option<ServedGraph>| {
        save_served(&store, &keys(), graph, &mut err);
        store.saves.borrow_mut().drain(..).collect::<Vec<String>>()
    };
    let every: Vec<String> = keys()
        .iter()
        .flat_map(|key| [graph_key(key), digest_key(key)])
        .collect();
    assert_eq!(save(served(b"graph", true)), every, "no digest saves once");
    assert_eq!(save(served(b"graph", true)), Vec::<String>::new());
    assert_eq!(save(served(b"graph", false)), Vec::<String>::new());
    assert_eq!(save(served(b"other", false)), every);
    assert_eq!(save(None), Vec::<String>::new());
    assert_eq!(
        store.blobs.borrow().get(&graph_key("second")),
        Some(&b"other".to_vec())
    );
    assert_eq!(String::from_utf8_lossy(&err), "");
}
