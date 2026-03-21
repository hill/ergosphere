// ---------------------------------------------------------------------------
// Camera — Mapping terminal cells to 3D rays
//
// The camera sits at a point in 3D space and looks toward the origin (where
// the black hole is). For each terminal cell (column, row), we compute a
// ray direction that passes "through" that cell as if the terminal were a
// window into the 3D scene.
//
// We also handle spherical-coordinate orbiting so the user can fly around
// the black hole interactively.
// ---------------------------------------------------------------------------

use crate::vec3::Vec3;
use crate::physics::SINGULARITY;

/// Compute the ray direction for a given terminal cell.
///
/// Maps a 2D grid position (col, row) to a 3D direction vector, creating
/// a perspective projection from the terminal grid into the scene. The
/// camera looks from `camera_pos` toward the singularity at the origin.
pub fn ray_direction(
    col: usize,
    row: usize,
    width: usize,
    height: usize,
    camera_pos: Vec3,
) -> Vec3 {
    // 55° balances framing: the disk (r = 6M to 30M) fills most of the
    // vertical view from the default camera distance of 50 units, with
    // enough margin to see the lensed images around the shadow.
    // Too wide (70°+) makes the black hole tiny; too narrow (<40°)
    // cuts off the outer disk.
    let fov_degrees: f64 = 55.0;

    // Convert FOV from degrees to radians (Rust's trig functions use radians).
    let fov_radians = fov_degrees.to_radians();

    // The "focal length" determines how far the virtual screen is from the
    // camera. Derived from the FOV: a wider FOV means a shorter focal length.
    // `tan()` is the tangent function — tan(angle) = opposite/adjacent.
    let focal_length = 1.0 / (fov_radians / 2.0).tan();

    // Aspect ratio correction. We need to account for two things:
    //
    // 1. The grid has more columns than rows (e.g. 200 cols x 50 rows)
    // 2. Each character cell is non-square — roughly 2x taller than wide
    //    (a typical monospace char might be 8px wide and 16px tall)
    //
    // What matters is the *pixel* aspect ratio of the whole terminal:
    //   physical width  = cols * char_width
    //   physical height = rows * char_height = rows * (2 * char_width)
    //   pixel_aspect    = (cols * char_width) / (rows * 2 * char_width)
    //                   = cols / (rows * 2)
    //
    // We apply this single correction to x. If your terminal font has a
    // different aspect ratio, tweak `char_height_ratio`.
    let char_height_ratio = 2.0;
    let pixel_aspect = (width as f64) / (height as f64 * char_height_ratio);

    // Map cell coordinates to normalized device coordinates (NDC).
    // NDC range from -1 to +1, with (0,0) at the center of the screen.
    // `as f64` converts the usize (unsigned integer) to a float — Rust
    // requires explicit type conversions, unlike C or Python.
    //
    // The `+ 0.5` centers the ray in the middle of each cell, not the corner.
    let ndc_x = ((col as f64 + 0.5) / width as f64) * 2.0 - 1.0;

    // Note the sign flip! Terminal rows go top-to-bottom, but our y-axis
    // points upward.
    let ndc_y = 1.0 - ((row as f64 + 0.5) / height as f64) * 2.0;

    // Build a "look-at" camera basis. This is a standard technique in 3D
    // graphics: we construct three perpendicular axes (forward, right, up)
    // based on where the camera is and what it's looking at.
    //
    // The basis lets us transform our 2D screen coordinates into 3D world
    // directions that properly aim toward the target. Without it, the camera
    // always looks along -z regardless of where it's positioned.
    let world_up = Vec3::new(0.0, 1.0, 0.0);
    let forward = (SINGULARITY - camera_pos).normalize(); // camera → target
    let right = forward.cross(world_up).normalize();       // perpendicular to forward and up
    let up = right.cross(forward);                         // true "up" for this camera angle

    // Combine the screen-space offsets with the camera basis. The ray
    // direction is: forward * focal_length + right * x + up * y,
    // then normalized to a unit vector.
    (forward * focal_length + right * (ndc_x * pixel_aspect) + up * ndc_y).normalize()
}

// ---------------------------------------------------------------------------
// Camera orbit — spherical coordinates
//
// To orbit the camera around the black hole, we use spherical coordinates:
//   - theta (θ) — horizontal angle, like longitude on Earth (0 to 2π)
//   - phi (φ)   — vertical angle, like latitude (0 = north pole, π = south pole)
//   - distance  — how far from the singularity
//
// We convert these to Cartesian (x, y, z) for the camera position. This is
// the standard spherical-to-Cartesian conversion:
//   x = r * sin(φ) * sin(θ)
//   y = r * cos(φ)
//   z = r * sin(φ) * cos(θ)
//
// When φ = π/4 (45°), the camera is at a 45° angle above the disk plane,
// giving a nice 3/4 view of the accretion disk.
// ---------------------------------------------------------------------------

/// Convert spherical coordinates to a Cartesian camera position.
pub fn spherical_to_cartesian(theta: f64, phi: f64, distance: f64) -> Vec3 {
    Vec3::new(
        distance * phi.sin() * theta.sin(),
        distance * phi.cos(),
        distance * phi.sin() * theta.cos(),
    )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- Ray direction ---

    #[test]
    fn test_ray_direction_center() {
        // The center of the screen should point toward the singularity.
        // With camera on the z-axis, the forward direction is (0, 0, -1).
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let dir = ray_direction(40, 20, 80, 40, camera);
        // The center ray should closely match the camera→origin direction.
        let expected = (SINGULARITY - camera).normalize();
        let dot = dir.dot(expected);
        assert!(dot > 0.99, "Center ray should point at singularity, dot = {}", dot);
    }

    #[test]
    fn test_ray_direction_center_elevated() {
        // Even with the camera above the origin, the center ray should aim
        // at the singularity, not straight along -z.
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let dir = ray_direction(40, 20, 80, 40, camera);
        let expected = (SINGULARITY - camera).normalize();
        let dot = dir.dot(expected);
        assert!(dot > 0.99, "Elevated center ray should aim at singularity, dot = {}", dot);
    }

    #[test]
    fn test_ray_direction_is_normalized() {
        let camera = Vec3::new(0.0, 20.0, 40.0);
        let dir = ray_direction(10, 5, 80, 40, camera);
        assert!((dir.length() - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_ray_direction_symmetry() {
        // Rays at horizontally symmetric positions should have mirrored
        // components along the camera's right axis.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let left = ray_direction(10, 20, 80, 40, camera);
        let right = ray_direction(69, 20, 80, 40, camera);
        assert!(
            (left.x + right.x).abs() < 0.01,
            "Symmetric rays should have opposite x: left.x={}, right.x={}",
            left.x,
            right.x
        );
    }

    // --- Spherical coordinates ---

    #[test]
    fn test_spherical_on_z_axis() {
        // theta=0, phi=π/2 should place the camera on the +z axis.
        let pos = spherical_to_cartesian(0.0, std::f64::consts::FRAC_PI_2, 50.0);
        assert!(pos.x.abs() < 1e-10, "x should be 0, got {}", pos.x);
        assert!(pos.y.abs() < 1e-10, "y should be 0, got {}", pos.y);
        assert!((pos.z - 50.0).abs() < 1e-10, "z should be 50, got {}", pos.z);
    }

    #[test]
    fn test_spherical_above() {
        // phi=0 should place the camera directly above (on +y axis).
        let pos = spherical_to_cartesian(0.0, 0.0, 50.0);
        assert!(pos.x.abs() < 1e-10);
        assert!((pos.y - 50.0).abs() < 1e-10, "y should be 50, got {}", pos.y);
        assert!(pos.z.abs() < 1e-10);
    }

    #[test]
    fn test_spherical_distance() {
        // The resulting position should always be `distance` away from origin.
        let pos = spherical_to_cartesian(1.2, 0.8, 50.0);
        assert!(
            (pos.length() - 50.0).abs() < 1e-10,
            "Distance should be 50, got {}",
            pos.length()
        );
    }
}