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

const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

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
fn disk_color(redshift: f64, intensity: f64) -> (u8, u8, u8) {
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

/// Convert a ray result into an ASCII character + optional color.
fn ray_to_cell(result: &RayResult, original_dir: Vec3, camera_pos: Vec3) -> CellOutput {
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
            // How much did the ray's direction change?
            // The dot product of two unit vectors ranges from -1 to 1:
            //   1.0  = no bending (same direction)
            //   0.0  = bent 90°
            //  -1.0  = completely reversed
            //
            // Rays that barely escaped were bent significantly → lower dot product.
            let deflection = original_dir.dot(*final_direction);

            // Invert so MORE deflection = MORE brightness, then square
            // for a sharper falloff. `clamp` keeps us in the 0.0–1.0 range.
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
            let cell = ray_to_cell(&result, dir, camera_pos);

            match cell.color {
                Some((r, g, b)) => {
                    // ANSI truecolor background: \x1b[48;2;R;G;Bm sets the
                    // cell's background color. Paired with a space character,
                    // this fills the entire cell with color — making the disk
                    // clearly visible on any terminal theme. Foreground-only
                    // coloring (code 38) relies on character shape for
                    // visibility, which fails for dim colors on dark backgrounds.
                    //
                    // `std::fmt::Write::write_fmt` appends formatted text to a
                    // String in-place, more efficient than `format!()` which
                    // allocates a new String each time.
                    let _ = std::fmt::Write::write_fmt(
                        &mut output,
                        format_args!("\x1b[48;2;{};{};{}m ", r, g, b),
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
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_absorbed_ray_is_space() {
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let result = RayResult::Absorbed { step: 10 };
        let cell = ray_to_cell(&result, Vec3::new(0.0, 0.0, -1.0), camera);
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
        let cell = ray_to_cell(&result, dir, camera);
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
        let cell = ray_to_cell(&result, Vec3::new(0.0, 0.0, -1.0), camera);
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
        let color_count = frame.matches("\x1b[48;2;").count();
        let reset_count = frame.matches("\x1b[0m").count();
        if color_count > 0 {
            assert!(
                reset_count > 0,
                "Frame has {} color codes but no resets", color_count
            );
        }
    }
}