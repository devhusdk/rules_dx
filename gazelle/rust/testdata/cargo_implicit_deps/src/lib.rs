use napi::bindgen_prelude::*;
use napi_derive::napi;
use wasm_bindgen::prelude::*;

macro_rules! getter {
    ($name:ident) => {
        pastey::paste! { pub fn [<get_ $name>]() {} }
    };
}

getter!(model);

#[napi]
pub fn count() -> u32 {
    0
}

#[wasm_bindgen]
pub async fn fetch_model() {}
