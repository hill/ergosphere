// ---------------------------------------------------------------------------
// ergosphere — library root
//
// This file is the crate's library entry point (`src/lib.rs`). It declares
// all modules and re-exports key types so that both the CLI binary
// (`src/main.rs`) and the WASM entry point (`src/wasm.rs`) can use them.
//
// --- How Rust's lib.rs / main.rs split works ---
//
// A Rust package can have both a library (`src/lib.rs`) and a binary
// (`src/main.rs`). The library is the "crate" — it owns the module tree
// and all shared code. The binary is a separate compilation unit that
// imports from the library using `use ergosphere::...`.
//
// This split is what makes WASM support possible: the library contains
// all the physics, rendering, and WASM bindings, while the CLI binary
// contains only the crossterm-specific terminal loop. When we compile
// for `wasm32-unknown-unknown`, Cargo builds just the library (producing
// a .wasm file) and skips the binary entirely.
// ---------------------------------------------------------------------------

// Declare submodules. These were previously in `main.rs`, but moving them
// here makes them part of the library — accessible to any target (CLI or
// WASM) that depends on this crate.
//
// `pub mod` makes each module publicly accessible. Without `pub`, other
// crates (including our own `main.rs` binary) couldn't import from them.
pub mod vec3;
pub mod camera;
pub mod physics;
pub mod disk;
pub mod render;

// The WASM module is only compiled when targeting WebAssembly.
//
// `#[cfg(target_arch = "wasm32")]` is a compile-time conditional — the
// compiler completely ignores this module on native builds (x86_64,
// aarch64, etc.). This means:
//   - `wasm-bindgen` is never linked for CLI builds
//   - `web-sys` APIs are never compiled for native targets
//   - No performance or binary size cost on native
//
// When you run `wasm-pack build`, Cargo sets `target_arch = "wasm32"`,
// and this module gets included — exposing the `BlackHoleRenderer` type
// to JavaScript.
#[cfg(target_arch = "wasm32")]
pub mod wasm;