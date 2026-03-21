// ---------------------------------------------------------------------------
// ergosphere — A terminal-based black hole renderer
//
// Renders a Schwarzschild black hole with an accretion disk using proper
// general-relativistic photon geodesics. The physics comes from Luminet (1979)
// and Page & Thorne (1974).
//
// The code is split into modules:
//   - vec3:    3D vector type with operator overloading
//   - camera:  ray direction computation and spherical camera orbit
//   - physics: Schwarzschild geodesic ray marching
//   - disk:    accretion disk redshift and flux calculations
//   - render:  ASCII + ANSI truecolor frame rendering
//
// Rust's module system works through the `mod` keyword. Each `mod foo;`
// declaration tells the compiler to look for `src/foo.rs` and include it
// as a submodule. Items marked `pub` in those files are accessible here
// via `crate::foo::ItemName` or after a `use` import.
// ---------------------------------------------------------------------------

// Declare submodules. The compiler looks for:
//   mod vec3;    → src/vec3.rs
//   mod camera;  → src/camera.rs
//   etc.
//
// This is Rust's way of organizing code into multiple files. Unlike many
// languages, files aren't automatically part of the build — you must
// explicitly declare them with `mod`.
mod vec3;
mod camera;
mod physics;
mod disk;
mod render;

// `use` imports bring specific items into scope so we don't have to write
// the full path every time. `crate::` refers to the root of our project.
use camera::spherical_to_cartesian;
use render::render_frame;

// ---------------------------------------------------------------------------
// Animation loop
//
// The interactive renderer:
//   1. Enters "raw mode" — the terminal stops buffering input and echoing
//      characters. Keypresses arrive instantly, one at a time.
//   2. Hides the cursor and clears the screen.
//   3. Each frame: renders to a string, writes it to stdout, then jumps
//      the cursor back to (0,0) for the next frame.
//   4. Polls for keyboard events between frames.
//   5. On exit: restores normal terminal mode.
//
// We use crossterm for all terminal manipulation. It's the most popular
// Rust crate for cross-platform terminal control.
// ---------------------------------------------------------------------------

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent},
    terminal::{self, ClearType},
    ExecutableCommand,
};

// `crossterm::terminal::EnterAlternateScreen` switches the terminal to a
// separate buffer (like how vim or less take over the screen). This prevents
// rendering artifacts from the main terminal buffer — scroll position,
// existing content, and prompt lines can't interfere with our output.
// `LeaveAlternateScreen` restores the original buffer on exit.
use std::io::{self, Write};
use std::time::{Duration, Instant};

fn main() -> io::Result<()> {
    // `io::stdout()` gives us a handle to standard output. We'll write
    // frames directly to it instead of using `println!`.
    let mut stdout = io::stdout();

    // Enter raw mode. Normally, the terminal collects input until you press
    // Enter, and echoes characters as you type. Raw mode disables both:
    // we get each keypress immediately and nothing is echoed. This is
    // essential for real-time controls.
    terminal::enable_raw_mode()?;

    // The `?` operator is Rust's way of propagating errors. If the function
    // returns an error, `?` immediately returns it to the caller. It's
    // shorthand for:
    //   match result {
    //       Ok(val) => val,
    //       Err(e) => return Err(e),
    //   }

    // Switch to the alternate screen buffer. This is what full-screen
    // terminal apps (vim, htop, less) use — a separate buffer that doesn't
    // interfere with the user's shell history or scroll position.
    stdout.execute(terminal::EnterAlternateScreen)?;

    // Hide cursor and clear screen. `execute!` is a crossterm macro that
    // writes terminal control sequences to the given writer.
    stdout.execute(cursor::Hide)?;
    stdout.execute(terminal::Clear(ClearType::All))?;

    // Camera state in spherical coordinates.
    // With natural units (M = 1), the black hole has event horizon at r = 2,
    // disk from r = 6 to r = 30. The camera at distance 50 frames the scene.
    let mut theta: f64 = 0.0;                       // horizontal orbit angle
    let mut phi: f64 = std::f64::consts::PI / 4.0;  // 45° above disk plane
    let mut distance: f64 = 50.0;                    // distance from singularity

    // Frame timing. `Instant::now()` captures the current time with high
    // precision. We use it to calculate how long each frame takes.
    let target_frame_time = Duration::from_millis(33); // ~30 FPS target

    // Main animation loop. `loop` creates an infinite loop in Rust —
    // we break out of it when the user presses 'q' or Escape.
    loop {
        let frame_start = Instant::now();

        // Get the current terminal size each frame (handles window resizing).
        // `crossterm::terminal::size()` returns (cols, rows) as u16.
        let (cols, rows) = terminal::size()?;
        let width = cols as usize;
        // Reserve 1 row to prevent the terminal from scrolling when we write
        // to the very last cell. Writing to position (rows-1, cols-1) can
        // trigger an automatic scroll in many terminals, pushing the first
        // row off-screen and making the image appear shifted upward.
        let height = (rows as usize).saturating_sub(1);

        // Convert spherical camera coords to a 3D position.
        let camera_pos = spherical_to_cartesian(theta, phi, distance);

        // Render the frame.
        let frame = render_frame(width, height, camera_pos);

        // Move cursor to top-left and write the frame. This overwrites the
        // previous frame in-place, avoiding the flicker that clearing and
        // re-drawing would cause.
        stdout.execute(cursor::MoveTo(0, 0))?;
        stdout.write_all(frame.as_bytes())?;

        // HUD: controls and camera state on the last terminal row.
        //
        // `\x1b[2m` enables "dim" text — a standard ANSI attribute that
        // renders text at reduced brightness, keeping the HUD visible but
        // not distracting from the scene.
        //
        // Rust source files are UTF-8, so Unicode characters like arrows
        // (←→↑↓), Greek letters (θ, φ), and box-drawing (│) can be used
        // directly in string literals — no special encoding needed.
        let hud = format!(
            "\x1b[{};1H\x1b[2m ←→↑↓ orbit  +/- zoom  r reset  q quit  │  θ={:.0}°  φ={:.0}°  d={:.0} \x1b[0m\x1b[K",
            rows,
            theta.to_degrees(),
            phi.to_degrees(),
            distance,
        );
        stdout.write_all(hud.as_bytes())?;

        stdout.flush()?;

        // --- Input handling ---
        // `event::poll()` checks if a keyboard event is waiting, with a
        // timeout. If no key was pressed within the timeout, we continue
        // to the next frame. This is non-blocking — the animation keeps
        // running even when no keys are pressed.
        //
        // We use the remaining frame time as the poll timeout, so we
        // don't spin-wait and waste CPU.
        let elapsed = frame_start.elapsed();
        let poll_time = target_frame_time.saturating_sub(elapsed);

        if event::poll(poll_time)? {
            // `event::read()` blocks until an event is available (but we
            // know one is ready because `poll` returned true).
            if let Event::Key(KeyEvent { code, .. }) = event::read()? {
                match code {
                    // Quit
                    KeyCode::Char('q') | KeyCode::Esc => break,

                    // Horizontal orbit: arrow keys rotate theta.
                    // The disk and its velocity field are both axially
                    // symmetric, so neither the silhouette nor the Doppler
                    // colors change. The background starfield rotates,
                    // revealing gravitational lensing of stars near the shadow.
                    KeyCode::Left => theta -= 0.15,
                    KeyCode::Right => theta += 0.15,

                    // Vertical orbit: arrow keys adjust phi.
                    // Clamp phi to avoid flipping over the poles, which
                    // would cause the camera to flip upside down (the
                    // cross product with world_up degenerates at the poles).
                    KeyCode::Up => phi = (phi - 0.1).max(0.1),
                    KeyCode::Down => phi = (phi + 0.1).min(std::f64::consts::PI - 0.1),

                    // Distance: +/- zoom in/out.
                    // Minimum distance keeps us outside the disk.
                    KeyCode::Char('+') | KeyCode::Char('=') => {
                        distance = (distance - 2.0).max(15.0);
                    }
                    KeyCode::Char('-') => {
                        distance = (distance + 2.0).min(200.0);
                    }

                    // Reset to default view
                    KeyCode::Char('r') => {
                        theta = 0.0;
                        phi = std::f64::consts::PI / 4.0;
                        distance = 50.0;
                    }

                    _ => {}
                }
            }
        }
    }

    // Cleanup: restore the terminal to its normal state. This is critical —
    // if we exit without doing this, the user's terminal stays in raw mode
    // (no echo, no line buffering) and becomes unusable until they run `reset`.
    //
    // The order matters: show cursor and leave alternate screen BEFORE
    // disabling raw mode, because these are terminal escape sequences that
    // need raw mode to be sent properly.
    stdout.execute(cursor::Show)?;
    stdout.execute(terminal::Clear(ClearType::All))?;
    stdout.execute(cursor::MoveTo(0, 0))?;
    stdout.execute(terminal::LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;

    Ok(())
}