// SPDX-License-Identifier: MIT
//! Shard 01 of the lifted code: `generated/vbwarioland/shard_01.rs` when `recomp lift` made it
//! (never committed), else empty.
#![allow(
    clippy::all,
    unused_mut,
    unused_variables,
    unreachable_code,
    unused_imports
)]

#[cfg(rc_lifted)]
include!(concat!(env!("RC_GENERATED"), "/shard_01.rs"));

// Without generated code the crate is empty but still built against the runtime.
#[cfg(not(rc_lifted))]
use rc_runtime as _;
