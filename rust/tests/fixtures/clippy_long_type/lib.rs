#![warn(unused_results)]
//! Fixture whose diagnostics name a type too long to print inline.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Drops the previous value of a nested map.
pub fn replace(map: &RefCell<BTreeMap<String, Rc<BTreeMap<String, Vec<String>>>>>) {
    map.borrow_mut().insert(String::new(), Rc::new(BTreeMap::new()));
}

pub const EXPERIMENT: u8 = 7;
