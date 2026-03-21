// ---------------------------------------------------------------------------
// ASCII + color rendering
//
// The brightness ramp maps intensity values to characters. Space (' ') is
// darkest, '@' is brightest. The human eye perceives these characters as
// having different visual "densities," creating the illusion of brightness
// in a monospace terminal.
//
// ANSI truecolor escape codes give the accretion disk its orange/cyan
// Doppler coloring. The disk uses background colors (code 48) so the
// entire cell is filled with color — much more visible than foreground-only
// characters on dark terminal themes:
//   \x1b[48;2;R;G;Bm   — set background color to RGB
//   \x1b[0m             — reset all attributes to default
//   \x1b[K              — erase from cursor to end of line
//   \x1b[row;colH       — move cursor to absolute position (1-indexed)
//
// This works in most modern terminals (iTerm2, Alacritty, kitty, Windows
// Terminal). The `COLORTERM=truecolor` env var indicates support.
// ---------------------------------------------------------------------------

use crate::vec3::Vec3;
use crate::camera::ray_direction;
use crate::physics::{RayResult, march_ray};
use crate::disk::{redshift_factor, observed_flux};

// The donut.c-style brightness ramp — a classic in ASCII graphics, made
// famous by Andy Sloane's spinning donut. Each character has a different
// visual "density" when rendered in a monospace font, creating the illusion
// of brightness gradients. More characters = smoother gradients.
pub const ASCII_RAMP: &[u8] = b" .,-~:;=!*#$@";

/// A rendered cell: an ASCII character plus an optional RGB color.
///
/// Using a tuple struct here — `(u8, u8, u8)` — is Rust's way of grouping
/// values without naming the fields. Fine for simple cases like RGB.
pub struct CellOutput {
    pub ch: char,
    pub color: Option<(u8, u8, u8)>, // `None` means use the terminal's default color
}

// ---------------------------------------------------------------------------
// Color mapping
//
// The color of each disk pixel depends on its redshift:
//   - Blueshifted (approaching, 1+z < 1) → cyan/white tones
//   - Redshifted (receding, 1+z > 1)     → orange/red tones
//   - Neutral (1+z ≈ 1)                  → warm yellow
//
// The intensity (observed flux) controls how bright the color is.
// ---------------------------------------------------------------------------

/// Map a redshift factor and intensity to an RGB color.
///
/// `redshift` is the (1+z) factor:
///   - < 1.0 → blueshift (approaching side) → cyan/white
///   - > 1.0 → redshift (receding side)     → orange/red
///
/// `intensity` is the observed flux, normalized to [0, 1].
pub fn disk_color(redshift: f64, intensity: f64) -> (u8, u8, u8) {
    // Convert the (1+z) factor to a -1..+1 "Doppler parameter" for blending.
    // (1+z) = 0.6 → d ≈ +1 (strong blueshift)
    // (1+z) = 1.0 → d = 0  (neutral)
    // (1+z) = 1.4 → d ≈ -1 (strong redshift)
    //
    // We invert and scale so that blueshift = positive, redshift = negative,
    // then clamp to [-1, 1].
    let d = ((1.0 - redshift) * 3.0).clamp(-1.0, 1.0);

    // Blend between amber (receding) and cyan (approaching).
    //   d = -1.0: full redshift  → (255, 160, 40)   warm amber
    //   d =  0.0: neutral        → (187, 190, 147)  warm gold
    //   d = +1.0: full blueshift → (120, 220, 255)  bright cyan
    //
    // `lerp` (linear interpolation) blends between two values:
    //   lerp(a, b, t) = a + (b - a) * t
    // We remap d from [-1, 1] to [0, 1] for the blend factor.
    let t = (d + 1.0) / 2.0;

    let base_r = 255.0 + (120.0 - 255.0) * t;
    let base_g = 160.0 + (220.0 - 160.0) * t;
    let base_b = 40.0 + (255.0 - 40.0) * t;

    // Gamma correction: applying a square root to the intensity boosts dim
    // values for better dynamic range. Without this, the (1+z)⁴ flux factor
    // compresses the receding side into near-zero brightness. Gamma maps:
    //   physical 0.1 → display 0.32
    //   physical 0.5 → display 0.71
    //   physical 1.0 → display 1.0  (unchanged)
    let display_intensity = intensity.sqrt();

    // Minimum brightness floor ensures the dimmest disk regions remain
    // visible. With background-colored cells (the entire cell is filled),
    // even 20% brightness produces a clearly tinted block.
    let min_brightness = 0.2;
    let adj = min_brightness + (1.0 - min_brightness) * display_intensity;

    let r = (base_r * adj).min(255.0);
    let g = (base_g * adj).min(255.0);
    let b = (base_b * adj).min(255.0);

    (r as u8, g as u8, b as u8)
}

// ---------------------------------------------------------------------------
// Starfield background
//
// A deterministic pseudo-random starfield gives the background visible
// structure. This serves two purposes:
//
//   1. Makes horizontal camera rotation visible — the disk is axially
//      symmetric (both its shape and velocity field), so rotating theta
//      doesn't change the disk's appearance at all. The starfield rotates
//      with the camera, providing clear visual feedback.
//
//   2. Reveals gravitational lensing — stars near the black hole shadow
//      appear displaced because we use the ray's *final* (lensed) direction,
//      not its original direction. This creates a visible distortion ring
//      around the shadow (an Einstein ring).
//
// The starfield divides the sky into a grid of cells and uses a seeded
// PRNG (`SmallRng` from the `rand` crate) to decide which cells contain
// stars. The `rand` crate is Rust's de facto standard for randomness:
//
//   - `SmallRng`: fast, non-cryptographic — good for games/simulations
//   - `StdRng`: cryptographically secure — good for security-sensitive code
//   - `thread_rng()`: per-thread, auto-seeded — good for one-off randomness
//
// All implement the `Rng` trait, which provides `.gen()`, `.gen_range()`,
// and other methods. The `SeedableRng` trait lets you create a generator
// from a fixed seed for reproducible results — essential here since we
// need the same star pattern every frame.
// ---------------------------------------------------------------------------

use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};

/// Generate a deterministic pseudo-random starfield from a sky direction.
///
/// Returns 0.0 for empty sky, or a brightness in [0.3, 1.0] for stars.
pub fn starfield_brightness(dir: Vec3) -> f64 {
    // Convert direction to spherical sky coordinates.
    // `atan2(z, x)` gives the azimuthal angle, `asin(y)` gives elevation.
    let sky_theta = dir.z.atan2(dir.x);
    let sky_phi = dir.y.asin();

    // Divide the sky into cells. Each cell either has a star or doesn't.
    // A smaller cell_size creates more potential star locations.
    let cell_size = 0.08;
    let cx = (sky_theta / cell_size).floor() as i64;
    let cy = (sky_phi / cell_size).floor() as i64;

    // Combine cell coordinates into a single u64 seed by placing cx in
    // the upper 32 bits and cy in the lower 32 bits. `seed_from_u64` runs
    // this through an internal mixer (splitmix64) with excellent avalanche
    // properties — even adjacent cells produce completely independent RNG
    // sequences, so stars are uniformly scattered with no visible patches.
    let seed = ((cx as u64) << 32) | ((cy as u64) & 0xFFFF_FFFF);
    let mut rng = SmallRng::seed_from_u64(seed);

    // `rng.random::<f64>()` produces a uniform value in [0.0, 1.0).
    // The turbofish `::<f64>` tells Rust which type to generate —
    // `random()` is generic over any type that implements the
    // `Distribution` trait (f64, u32, bool, etc.).
    //
    // In rand 0.8 this method was called `gen()`, but Rust 2024 edition
    // reserved `gen` as a keyword (for future generator syntax), so rand
    // 0.9 renamed it to `random()`.
    let h: f64 = rng.random();

    if h > 0.96 {
        // ~4% of cells contain a star. A second `.random()` call continues
        // the same RNG sequence, giving an independent brightness value.
        0.3 + 0.7 * rng.random::<f64>()
    } else {
        0.0
    }
}

/// Compute the visual output for a single ray result.
///
/// This is the core rendering function that maps physics results to visual
/// data. It's public so that both the ANSI renderer (CLI) and the RGBA/HTML
/// renderers (WASM) can use the same computation.
pub fn render_cell(result: &RayResult, original_dir: Vec3, camera_pos: Vec3) -> CellOutput {
    match result {
        RayResult::Absorbed { .. } => CellOutput {
            ch: ' ',
            color: None,
        },

        RayResult::DiskHit { hit_pos, disk_radius } => {
            // Compute the redshift factor (1+z) combining gravitational
            // and Doppler contributions.
            let z = redshift_factor(*hit_pos, *disk_radius, camera_pos);

            // Compute observed flux: intrinsic emission modified by (1+z)⁴.
            // This makes the approaching side dramatically brighter and the
            // receding side much dimmer.
            let intensity = observed_flux(*disk_radius, z);

            let color = disk_color(z, intensity);
            let index = (intensity * (ASCII_RAMP.len() - 1) as f64) as usize;
            let ch = ASCII_RAMP[index] as char;

            CellOutput {
                ch,
                color: Some(color),
            }
        }

        RayResult::Escaped { final_direction } => {
            // Check for background stars using the lensed direction.
            // Because the ray was deflected by gravity, the final direction
            // differs from the original — stars near the shadow appear
            // shifted from their true positions. This is gravitational
            // lensing: the same effect that lets astronomers see galaxies
            // behind massive clusters.
            let star = starfield_brightness(*final_direction);

            if star > 0.0 {
                // Bright stars get '*', dimmer ones get '.'
                let ch = if star > 0.7 { '*' } else { '.' };
                CellOutput { ch, color: None }
            } else {
                // No star: show gravitational lensing as brightness.
                // The dot product measures how much the ray was bent.
                let deflection = original_dir.dot(*final_direction);
                let brightness = (1.0 - deflection).clamp(0.0, 1.0);
                let brightness = brightness * brightness;

                let index = (brightness * (ASCII_RAMP.len() - 1) as f64) as usize;
                CellOutput {
                    ch: ASCII_RAMP[index] as char,
                    color: None,
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Frame rendering
// ---------------------------------------------------------------------------

/// Render a complete frame of the black hole scene as a string with ANSI
/// truecolor escape codes for the accretion disk.
pub fn render_frame(width: usize, height: usize, camera_pos: Vec3) -> String {
    let mut output = String::with_capacity(width * height * 24);

    // Track whether the previous cell had a background color, so we know
    // when to emit a reset sequence.
    let mut prev_was_colored = false;

    for row in 0..height {
        // Position cursor at the start of this row using the ANSI CUP
        // (Cursor Position) escape: \x1b[{row};{col}H (1-indexed).
        //
        // Previous versions used newlines (\n) between rows, but that
        // breaks when the row content is exactly as wide as the terminal:
        // many terminals auto-wrap the cursor after the last column, so
        // the \n causes a double line advance — creating blank lines
        // between every row and pushing the image into the top half.
        //
        // Explicit cursor positioning bypasses line wrapping entirely.
        let _ = std::fmt::Write::write_fmt(
            &mut output,
            format_args!("\x1b[{};1H", row + 1),
        );

        for col in 0..width {
            let dir = ray_direction(col, row, width, height, camera_pos);
            let result = march_ray(camera_pos, dir);
            let cell = render_cell(&result, dir, camera_pos);

            match cell.color {
                Some((r, g, b)) => {
                    // ANSI truecolor: \x1b[38;2;R;G;Bm sets the foreground
                    // color, \x1b[48;2;R;G;Bm sets the background. Using both
                    // gives a colored ASCII character on a colored background —
                    // the character provides brightness texture while the
                    // background ensures the cell is always visible, even for
                    // dim colors on dark terminal themes.
                    let _ = std::fmt::Write::write_fmt(
                        &mut output,
                        format_args!("\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m{}",
                            // Foreground: brightened version of the color for
                            // the ASCII character to pop against the background.
                            (r as u16).min(255), (g as u16).min(255), (b as u16).min(255),
                            // Background: dimmed version fills the cell.
                            r / 3, g / 3, b / 3,
                            cell.ch),
                    );
                    prev_was_colored = true;
                }
                None => {
                    // Reset color if the previous cell had a background, so we
                    // don't bleed the disk color into non-disk characters.
                    if prev_was_colored {
                        output.push_str("\x1b[0m");
                        prev_was_colored = false;
                    }
                    output.push(cell.ch);
                }
            }
        }
        // Reset colors BEFORE clearing the line — otherwise \x1b[K would
        // fill the remainder with the active background color.
        if prev_was_colored {
            output.push_str("\x1b[0m");
            prev_was_colored = false;
        }
        // \x1b[K (Erase in Line) removes leftover characters from previous
        // frames that were wider (e.g., after terminal resize).
        output.push_str("\x1b[K");
    }

    output
}

// ---------------------------------------------------------------------------
// RGBA pixel buffer rendering (for HTML Canvas / WASM)
//
// Instead of ASCII characters with ANSI escape codes, this produces a flat
// array of RGBA bytes — one (R, G, B, A) quadruplet per pixel. JavaScript
// can pass this directly to `CanvasRenderingContext2d.putImageData()`.
//
// The mapping from CellOutput to RGBA:
//   - Disk hit with color  → use the RGB color at full alpha
//   - Absorbed (black hole) → pure black (0, 0, 0, 255)
//   - Escaped (star or lensing) → grayscale based on ASCII ramp position
//
// The `pub` visibility lets `wasm.rs` call this function. On native builds
// it's unused, but the compiler optimizes away unreachable code.
// ---------------------------------------------------------------------------

/// Render a frame as an RGBA pixel buffer for HTML Canvas.
///
/// Returns a `Vec<u8>` of length `width * height * 4`, where each pixel
/// is 4 bytes: [R, G, B, A]. Pixels are in row-major order, top-to-bottom,
/// left-to-right — matching the layout expected by `ImageData`.
pub fn render_frame_rgba(width: usize, height: usize, camera_pos: Vec3) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    for row in 0..height {
        for col in 0..width {
            let dir = ray_direction(col, row, width, height, camera_pos);
            let result = march_ray(camera_pos, dir);
            let cell = render_cell(&result, dir, camera_pos);

            let idx = (row * width + col) * 4;

            match cell.color {
                Some((r, g, b)) => {
                    pixels[idx]     = r;
                    pixels[idx + 1] = g;
                    pixels[idx + 2] = b;
                    pixels[idx + 3] = 255;
                }
                None => {
                    // Non-disk pixel: convert ASCII ramp position to grayscale.
                    let brightness = match ASCII_RAMP.iter().position(|&c| c == cell.ch as u8) {
                        Some(pos) => ((pos as f64 / (ASCII_RAMP.len() - 1) as f64) * 255.0) as u8,
                        None => if cell.ch == '*' { 200 } else if cell.ch == '.' { 100 } else { 0 },
                    };
                    pixels[idx]     = brightness;
                    pixels[idx + 1] = brightness;
                    pixels[idx + 2] = brightness;
                    pixels[idx + 3] = 255;
                }
            }
        }
    }

    pixels
}

// ---------------------------------------------------------------------------
// HTML rendering (for ASCII mode in the browser)
//
// The browser equivalent of our ANSI renderer: instead of escape codes,
// we generate HTML `<span>` elements with inline CSS `color` and
// `background` properties. The output is meant to be set as the
// `innerHTML` of a `<pre>` element.
//
// Non-breaking spaces (`\u{00A0}`) replace regular spaces because HTML
// collapses consecutive whitespace — `<pre>` handles this for the outer
// element, but spaces inside spans can still collapse in some browsers.
// ---------------------------------------------------------------------------

/// Render a frame as HTML with colored `<span>` elements.
///
/// Returns an HTML fragment suitable for inserting into a `<pre>` element.
/// Disk pixels get colored spans; non-disk pixels are plain characters.
pub fn render_frame_ascii_html(width: usize, height: usize, camera_pos: Vec3) -> String {
    let mut html = String::with_capacity(width * height * 40);

    for row in 0..height {
        for col in 0..width {
            let dir = ray_direction(col, row, width, height, camera_pos);
            let result = march_ray(camera_pos, dir);
            let cell = render_cell(&result, dir, camera_pos);

            match cell.color {
                Some((r, g, b)) => {
                    // Disk cell: colored span with foreground and background,
                    // matching the terminal's layered appearance.
                    let _ = std::fmt::Write::write_fmt(
                        &mut html,
                        format_args!(
                            "<span style=\"color:rgb({},{},{});background:rgb({},{},{})\">",
                            r, g, b,
                            r / 3, g / 3, b / 3,
                        ),
                    );
                    // HTML-escape characters that conflict with tag syntax.
                    match cell.ch {
                        '<' => html.push_str("&lt;"),
                        '>' => html.push_str("&gt;"),
                        '&' => html.push_str("&amp;"),
                        c   => html.push(c),
                    }
                    html.push_str("</span>");
                }
                None => {
                    // Non-disk cell: plain character, no styling.
                    match cell.ch {
                        ' ' => html.push('\u{00A0}'),  // non-breaking space
                        '<' => html.push_str("&lt;"),
                        '>' => html.push_str("&gt;"),
                        '&' => html.push_str("&amp;"),
                        c   => html.push(c),
                    }
                }
            }
        }
        html.push('\n');
    }

    html
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_absorbed_ray_is_space() {
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let result = RayResult::Absorbed { step: 10 };
        let cell = render_cell(&result, Vec3::new(0.0, 0.0, -1.0), camera);
        assert_eq!(cell.ch, ' ');
        assert!(cell.color.is_none());
    }

    #[test]
    fn test_escaped_undeflected_ray_is_dim() {
        // No deflection = far from the black hole = dim character.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let dir = Vec3::new(0.0, 0.0, -1.0);
        let result = RayResult::Escaped {
            final_direction: dir,
        };
        let cell = render_cell(&result, dir, camera);
        assert!(" .:".contains(cell.ch), "Undeflected ray should be dim, got '{}'", cell.ch);
        assert!(cell.color.is_none(), "Escaped rays shouldn't have color");
    }

    #[test]
    fn test_disk_hit_has_color() {
        // A disk hit should produce a colored cell.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let result = RayResult::DiskHit {
            hit_pos: Vec3::new(10.0, 0.0, 0.0),
            disk_radius: 10.0,
        };
        let cell = render_cell(&result, Vec3::new(0.0, 0.0, -1.0), camera);
        assert!(cell.color.is_some(), "Disk hit should produce a color");
    }

    #[test]
    fn test_disk_color_blueshift_is_cooler() {
        // Blueshifted side should have more blue, less red.
        let (r_blue, _, b_blue) = disk_color(0.7, 1.0);  // blueshift (1+z < 1)
        let (r_red, _, b_red) = disk_color(1.3, 1.0);    // redshift (1+z > 1)
        assert!(b_blue > b_red, "Blueshift should have more blue: blue_b={}, red_b={}", b_blue, b_red);
        assert!(r_red > r_blue, "Redshift should have more red: red_r={}, blue_r={}", r_red, r_blue);
    }

    #[test]
    fn test_disk_color_zero_intensity_is_dim() {
        // With zero physical intensity, the brightness floor keeps the pixel
        // visible on dark backgrounds — it won't be pure black.
        let (r, g, b) = disk_color(1.0, 0.0);
        assert!(r < 50 && g < 50 && b < 50,
            "Zero intensity should be very dim, got ({}, {}, {})", r, g, b);
    }

    #[test]
    fn test_render_frame_has_ansi_codes() {
        // The frame should contain the ANSI escape character, proving that
        // colored disk output is being generated.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let frame = render_frame(40, 20, camera);
        assert!(
            frame.contains('\x1b'),
            "Frame should contain ANSI color codes from the accretion disk"
        );
    }

    #[test]
    fn test_render_frame_has_reset_codes() {
        // Every color sequence should eventually be followed by a reset,
        // so we don't leak color into the user's terminal.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let frame = render_frame(40, 20, camera);
        let color_count = frame.matches("\x1b[38;2;").count();
        let reset_count = frame.matches("\x1b[0m").count();
        if color_count > 0 {
            assert!(
                reset_count > 0,
                "Frame has {} color codes but no resets", color_count
            );
        }
    }

    // --- RGBA rendering ---

    #[test]
    fn test_render_frame_rgba_correct_length() {
        // The RGBA buffer should be exactly width * height * 4 bytes.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let pixels = render_frame_rgba(10, 5, camera);
        assert_eq!(
            pixels.len(),
            10 * 5 * 4,
            "RGBA buffer should be width * height * 4 bytes"
        );
    }

    #[test]
    fn test_render_frame_rgba_has_opaque_alpha() {
        // Every pixel's alpha channel should be 255 (fully opaque).
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let pixels = render_frame_rgba(10, 5, camera);
        for i in (3..pixels.len()).step_by(4) {
            assert_eq!(pixels[i], 255, "All pixels should have full alpha");
        }
    }

    // --- HTML rendering ---

    #[test]
    fn test_render_frame_ascii_html_has_spans() {
        // The HTML output should contain `<span` elements for disk pixels.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let html = render_frame_ascii_html(40, 20, camera);
        assert!(
            html.contains("<span"),
            "HTML output should contain span elements for disk"
        );
    }

    #[test]
    fn test_render_frame_ascii_html_has_newlines() {
        // Each row should end with a newline.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let html = render_frame_ascii_html(10, 5, camera);
        let newline_count = html.matches('\n').count();
        assert_eq!(
            newline_count, 5,
            "Should have one newline per row, got {}",
            newline_count
        );
    }
}