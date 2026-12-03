// SPDX-License-Identifier: MIT
//! The player module exports its function table, growable: the page puts the code module's
//! functions into it (`rc-emit-wasm`), and the runtime calls them through it.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("wasm") {
        println!("cargo::rustc-link-arg-cdylib=--export-table");
        println!("cargo::rustc-link-arg-cdylib=--growable-table");
    }
}
