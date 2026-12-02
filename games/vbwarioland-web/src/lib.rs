// SPDX-License-Identifier: MIT
//! The browser player's runtime module (docs/PLAN.md, M8), as TechnoMageRecomp's
//! `technomage-web`: the runtime and the hardware built for `wasm32-unknown-unknown` with plain
//! imports from `web/player.js` (no SDL). The guest runs as a JSPI coroutine that gives way at
//! every frame; the picture is drawn by the renderer module (`rc-render` with wgpu on WebGPU or
//! WebGL2, built separately with wasm-bindgen: docs/PLAN.md, decision log).
