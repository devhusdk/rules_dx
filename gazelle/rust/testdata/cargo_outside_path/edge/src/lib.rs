use serde::Serialize;

pub fn named<T: Serialize>(_item: T) {
    outer::ping();
}
