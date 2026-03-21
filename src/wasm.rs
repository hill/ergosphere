// ---------------------------------------------------------------------------
// WASM bindings — Browser entry point
//
// This module is only compiled when targeting WebAssembly:
//   cargo build --target wasm32-unknown-unknown
//
// It uses `wasm-bindgen` to expose Rust types and functions to JavaScript.
// The `#[wasm_bindgen]` attribute generates JavaScript glue code that
// handles type conversions between Rust and JS:
//
//   - Rust `String` ↔ JS `string` (copied across the WASM boundary)
//   - Rust `Vec<u8>` ↔ JS `Uint8Array` (copied; use Clamped for ImageData)
//   - Rust structs ↔ JS objects (via generated wrapper classes)
//
// --- How this fits together ---
//
// The JavaScript side (in `web/index.html`) does:
//   1. `import init, { BlackHoleRenderer } from './pkg/ergosphere.js'`
//   2. `await init()` — downloads and compiles the .wasm binary
//   3. `const renderer = new BlackHoleRenderer()` — calls our constructor
//   4. Each frame: `renderer.render_to_canvas(width, height, timestamp)`
//      returns an RGBA pixel buffer for `putImageData()`
//
// The `web-sys` crate provides Rust bindings to Web APIs. Each API must
// be explicitly enabled in Cargo.toml features to keep binary size small.
// ---------------------------------------------------------------------------

use wasm_bindgen::prelude::*;

use crate::camera::spherical_to_cartesian;
use crate::render::{render_frame_rgba, render_frame_ascii_html};

// ---------------------------------------------------------------------------
// `#[wasm_bindgen(start)]` marks a function that runs automatically when
// the WASM module is instantiated — like a `main()` for the browser.
//
// We use it to set up a panic hook so that Rust panics show up as readable
// error messages in the browser console instead of the cryptic
// "unreachable executed" that WASM normally produces.
//
// `web_sys::console::error_1()` is the Rust binding for `console.error()`.
// The `_1` suffix means "one argument" — web-sys generates numbered
// variants because Rust doesn't have variadic functions like JavaScript.
// ---------------------------------------------------------------------------

/// Called automatically when the WASM module loads.
#[wasm_bindgen(start)]
pub fn wasm_main() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&format!("Rust panic: {}", info).into());
    }));
}

// ---------------------------------------------------------------------------
// BlackHoleRenderer — the main WASM-exposed type
//
// JavaScript creates an instance with `new BlackHoleRenderer()` and calls
// `render_to_canvas()` or `render_to_ascii()` each frame. The struct holds
// the camera state (theta, phi, distance) and auto-rotation logic.
//
// --- Why a struct instead of free functions? ---
//
// A struct lets JavaScript hold persistent state (camera position, rotation
// mode) across frames without passing it back and forth. wasm-bindgen
// generates a JS class wrapper, so the API feels natural:
//
//   const renderer = new BlackHoleRenderer();
//   renderer.render_to_canvas(800, 600, performance.now());
//   renderer.on_mouse_drag(10, -5, performance.now());
//
// The `#[wasm_bindgen]` on the struct makes it visible to JS. On the
// `impl` block, it exposes individual methods. Private fields stay
// private — JS can only interact through the public methods.
// ---------------------------------------------------------------------------

#[wasm_bindgen]
pub struct BlackHoleRenderer {
    /// Horizontal orbit angle (radians). Increases = rotate right.
    theta: f64,
    /// Vertical orbit angle (radians). 0 = directly above, PI = below.
    phi: f64,
    /// Camera distance from the singularity.
    distance: f64,

    /// Whether auto-rotation is currently active.
    auto_rotating: bool,
    /// Timestamp (ms) when auto-rotation should resume after user input.
    /// We use f64 because JavaScript's `performance.now()` returns a
    /// double-precision float (DOMHighResTimeStamp).
    auto_rotate_resume_at: f64,
}

// `#[wasm_bindgen]` on the `impl` block exposes these methods to JS.
// Each `pub fn` becomes a method on the generated JS class.
#[wasm_bindgen]
impl BlackHoleRenderer {
    // `#[wasm_bindgen(constructor)]` tells wasm-bindgen to expose this
    // as the JS constructor: `new BlackHoleRenderer()`. Without this
    // attribute, JS couldn't create instances — it would only see
    // static methods.
    #[wasm_bindgen(constructor)]
    pub fn new() -> BlackHoleRenderer {
        BlackHoleRenderer {
            theta: 0.0,
            phi: std::f64::consts::PI / 4.0,  // 45° above disk plane
            distance: 50.0,
            auto_rotating: true,
            auto_rotate_resume_at: 0.0,
        }
    }

    /// Advance auto-rotation and render to an RGBA pixel buffer.
    ///
    /// `timestamp` comes from `requestAnimationFrame` or `performance.now()`
    /// — milliseconds since the page loaded.
    ///
    /// Returns the pixel data as a `Vec<u8>` which wasm-bindgen converts
    /// to a JS `Uint8Array`. The JS side wraps this in `Uint8ClampedArray`
    /// and passes it to `new ImageData(...)` for canvas rendering.
    pub fn render_to_canvas(&mut self, width: usize, height: usize, timestamp: f64) -> Vec<u8> {
        self.tick_auto_rotate(timestamp);
        let camera_pos = spherical_to_cartesian(self.theta, self.phi, self.distance);
        render_frame_rgba(width, height, camera_pos)
    }

    /// Render to ASCII HTML (for the `<pre>` element toggle).
    ///
    /// Returns an HTML string with `<span>` elements for colored disk
    /// cells. The JS side sets `pre.innerHTML = renderer.render_to_ascii(...)`.
    pub fn render_to_ascii(&mut self, width: usize, height: usize, timestamp: f64) -> String {
        self.tick_auto_rotate(timestamp);
        let camera_pos = spherical_to_cartesian(self.theta, self.phi, self.distance);
        render_frame_ascii_html(width, height, camera_pos)
    }

    // -----------------------------------------------------------------------
    // Input handlers
    //
    // Called from JavaScript event listeners (mousedown, mousemove, wheel,
    // keydown). Each one pauses auto-rotation for 3 seconds so the user's
    // view isn't immediately overridden by the slow rotation.
    //
    // The `timestamp` parameter is `performance.now()` from the JS side —
    // we use it to track when to resume auto-rotation.
    // -----------------------------------------------------------------------

    /// Handle mouse drag (or touch drag). `dx` and `dy` are pixel deltas.
    pub fn on_mouse_drag(&mut self, dx: f64, dy: f64, timestamp: f64) {
        self.pause_auto_rotate(timestamp);
        // Scale mouse pixels to radians. 200px of drag ≈ 1 radian.
        self.theta += dx * 0.005;
        self.phi = (self.phi - dy * 0.005).clamp(0.1, std::f64::consts::PI - 0.1);
    }

    /// Handle scroll wheel for zoom. `delta` is positive = zoom out.
    pub fn on_scroll(&mut self, delta: f64, timestamp: f64) {
        self.pause_auto_rotate(timestamp);
        self.distance = (self.distance + delta * 0.5).clamp(15.0, 200.0);
    }

    /// Handle keyboard input. Returns `true` if the key was recognized.
    ///
    /// `key` is the `KeyboardEvent.key` value from JavaScript — strings
    /// like "ArrowLeft", "+", "r", etc.
    pub fn on_key(&mut self, key: &str, timestamp: f64) -> bool {
        self.pause_auto_rotate(timestamp);
        match key {
            "ArrowLeft"  => { self.theta -= 0.15; true }
            "ArrowRight" => { self.theta += 0.15; true }
            "ArrowUp"    => { self.phi = (self.phi - 0.1).max(0.1); true }
            "ArrowDown"  => { self.phi = (self.phi + 0.1).min(std::f64::consts::PI - 0.1); true }
            "+" | "="    => { self.distance = (self.distance - 2.0).max(15.0); true }
            "-"          => { self.distance = (self.distance + 2.0).min(200.0); true }
            "r"          => { self.reset(); true }
            _ => false
        }
    }

    /// Reset camera to default position and resume auto-rotation.
    pub fn reset(&mut self) {
        self.theta = 0.0;
        self.phi = std::f64::consts::PI / 4.0;
        self.distance = 50.0;
        self.auto_rotating = true;
    }

    // --- HUD getters (for JavaScript to display camera state) ---

    /// Current horizontal angle in degrees.
    pub fn theta_degrees(&self) -> f64 { self.theta.to_degrees() }
    /// Current vertical angle in degrees.
    pub fn phi_degrees(&self) -> f64 { self.phi.to_degrees() }
    /// Current camera distance.
    pub fn distance(&self) -> f64 { self.distance }
}

// Private helper methods — not exposed to JavaScript.
//
// In Rust, a second `impl` block without `#[wasm_bindgen]` keeps these
// methods internal. wasm-bindgen only generates JS bindings for methods
// in annotated `impl` blocks.
impl BlackHoleRenderer {
    /// Advance theta if auto-rotation is active.
    ///
    /// After 3 seconds of no user input, auto-rotation resumes.
    /// The rotation speed (~0.003 rad/frame at 30fps ≈ 5°/second)
    /// is slow enough to appreciate the scene but fast enough to
    /// see the starfield shifting.
    fn tick_auto_rotate(&mut self, timestamp: f64) {
        if !self.auto_rotating && timestamp > self.auto_rotate_resume_at {
            self.auto_rotating = true;
        }
        if self.auto_rotating {
            self.theta += 0.003;
        }
    }

    /// Pause auto-rotation for 3 seconds after user input.
    fn pause_auto_rotate(&mut self, timestamp: f64) {
        self.auto_rotating = false;
        self.auto_rotate_resume_at = timestamp + 3000.0;
    }
}