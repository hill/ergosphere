// ---------------------------------------------------------------------------
// Schwarzschild geodesic physics
//
// A black hole warps spacetime around it. Light passing nearby doesn't
// travel in a straight line — it curves toward the singularity. This is
// "gravitational lensing."
//
// The Schwarzschild metric describes spacetime around a non-rotating,
// uncharged black hole — the simplest case in general relativity, discovered
// by Karl Schwarzschild in 1916. Photon trajectories in this metric can be
// computed analytically using elliptic integrals (as in Luminet 1979), or
// numerically integrated as geodesic equations — which is what we do here,
// because it allows real-time rendering from any camera position.
//
// Natural units: G = c = 1, M = 1 (black hole mass).
// This means the Schwarzschild radius r_s = 2GM/c² = 2.
// ---------------------------------------------------------------------------

use crate::vec3::Vec3;

// ---------------------------------------------------------------------------
// Physical constants in natural units (G = c = 1, M = 1)
//
// These aren't tuning knobs — they're fixed by the physics:
//   - Event horizon at r = 2M = 2 (the Schwarzschild radius)
//   - Photon sphere at r = 3M = 3 (unstable circular photon orbits)
//   - ISCO at r = 6M = 6 (innermost stable circular orbit for matter)
//
// The shadow of the black hole (as seen from infinity) has an apparent
// radius of b_critical = 3√3 M ≈ 5.196. This is larger than the event
// horizon because photons with impact parameter b < b_critical get
// captured even if they never cross the horizon.
// ---------------------------------------------------------------------------

/// Black hole mass in natural units. Everything scales with this.
pub const BH_MASS: f64 = 1.0;

/// Schwarzschild radius: r_s = 2GM/c² = 2M. The event horizon — once
/// inside, nothing escapes. Not even light.
pub const EVENT_HORIZON_RADIUS: f64 = 2.0 * BH_MASS;

/// The photon sphere at r = 3M. Photons can orbit the black hole here,
/// but the orbits are unstable — any tiny perturbation sends them either
/// spiraling in or escaping to infinity. This creates the bright "photon
/// ring" visible in images of black holes.
pub const PHOTON_SPHERE_RADIUS: f64 = 3.0 * BH_MASS;

/// The singularity sits at the origin of our coordinate system.
pub const SINGULARITY: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

/// Number of integration steps per ray. 500 steps at 0.2 units each covers
/// 100 units of path length — enough for light to travel from the camera
/// (~50 units out) past the black hole and escape.
const N_STEPS: usize = 500;

/// Distance the ray travels per integration step. Smaller = more
/// accurate but needs more steps to cover the same distance.
const STEP_SIZE: f64 = 0.2;

// ---------------------------------------------------------------------------
// Accretion disk parameters
//
// An accretion disk is a flat ring of gas and dust spiraling into the black
// hole. As matter falls inward, friction and compression heat it to extreme
// temperatures — millions of degrees in reality, emitting X-rays.
//
// The disk lies in the XZ plane (y = 0), forming a flat torus (donut shape)
// between an inner and outer radius.
//
// The inner edge is at the ISCO (innermost stable circular orbit) — r = 6M
// for a non-spinning Schwarzschild black hole. Below this radius, no stable
// orbits exist; matter plunges straight into the black hole.
//
// The outer edge is conventionally taken at 30M (following Luminet 1979).
// ---------------------------------------------------------------------------

/// Inner edge at the ISCO. Below this, matter cannot orbit — it plunges
/// inward on a ballistic trajectory.
pub const DISK_INNER_RADIUS: f64 = 6.0 * BH_MASS;

/// Outer edge. Beyond this, gas is too diffuse to glow visibly.
/// Luminet (1979) uses 30M as a standard choice.
pub const DISK_OUTER_RADIUS: f64 = 30.0 * BH_MASS;

/// Half-thickness of the disk for intersection detection. Real accretion
/// disks are incredibly thin relative to their width. We use a small but
/// non-zero value so rays can detect when they cross the plane.
pub const DISK_THICKNESS: f64 = 0.1;

// ---------------------------------------------------------------------------
// Ray result
// ---------------------------------------------------------------------------

/// The result of marching a single ray through the scene.
///
/// In Rust, `enum` is much more powerful than in most languages — each variant
/// can carry different data. This is called a "tagged union" or "sum type."
/// The compiler forces us to handle every possible outcome, preventing bugs.
#[derive(Debug, PartialEq)]
pub enum RayResult {
    /// The ray fell into the black hole. `step` records when it was absorbed.
    Absorbed { step: usize },

    /// The ray hit the accretion disk.
    DiskHit {
        /// Where on the disk the ray landed (needed for redshift calculation).
        hit_pos: Vec3,
        /// Cylindrical radius where the ray hit the disk (distance from
        /// singularity in the XZ plane). Needed for flux calculation.
        disk_radius: f64,
    },

    /// The ray escaped to infinity. `final_direction` is where it ended up
    /// pointing — useful for starfield lookups.
    Escaped { final_direction: Vec3 },
}

// ---------------------------------------------------------------------------
// Schwarzschild geodesic ray marching
//
// For photons (null geodesics) in the Schwarzschild metric, the exact 3D
// acceleration in Cartesian coordinates is:
//
//     a = -3M · h² / r⁵ · x
//
// where:
//   - M is the black hole mass
//   - h = |x × v| is the specific angular momentum of the photon orbit
//   - r = |x| is the distance from the singularity
//   - x is the position vector
//
// This comes from the Schwarzschild geodesic equation for null particles.
// The derivation starts from the effective potential:
//
//     V(r) = (1 - r_s/r) · L²/r²
//
// where r_s = 2M and L is the conserved angular momentum. Differentiating
// and converting to 3D Cartesian gives the formula above.
//
// Key properties of this acceleration:
//   - Directed toward the singularity (attractive)
//   - Scales as 1/r⁵ (falls off MUCH faster than Newtonian 1/r²)
//   - Proportional to h² — radial photons (h=0) travel undeflected
//   - Produces the correct photon sphere at r = 3M
//   - Gives the correct shadow size (b_crit = 3√3 M)
// ---------------------------------------------------------------------------

/// March a ray through the Schwarzschild gravitational field.
///
/// Uses the exact geodesic acceleration for null particles:
///   a = -3M · h² / r⁵ · x
pub fn march_ray(ray_pos: Vec3, ray_dir: Vec3) -> RayResult {
    // `mut` marks these as mutable. Rust variables are immutable by default —
    // you have to explicitly opt in to mutation, making it clear which values
    // change over time.
    let mut pos = ray_pos;
    let mut dir = ray_dir.normalize();

    for step in 0..N_STEPS {
        // Remember the y position before stepping — we need it to detect
        // when the ray crosses the disk plane (y = 0).
        let prev_y = pos.y;

        // Advance the ray one step forward
        pos = pos + dir * STEP_SIZE;

        // Distance from singularity
        let r_sq = pos.length_squared();
        let r = r_sq.sqrt();

        // Event horizon check: if we're inside r_s = 2M, this ray has been
        // captured. In real physics, once past the event horizon all paths
        // through spacetime lead to the singularity — there is no escape.
        if r < EVENT_HORIZON_RADIUS {
            return RayResult::Absorbed { step };
        }

        // --- Accretion disk intersection ---
        // The disk is a flat ring lying in the XZ plane (y = 0). We detect
        // a crossing when the ray's y-coordinate changes sign between steps,
        // or when it's within DISK_THICKNESS of y = 0.
        //
        // A sign change in y means the ray crossed from one side of the disk
        // plane to the other. We also check absolute proximity (|y| < thickness)
        // to catch rays that travel nearly parallel to the plane.
        let crossed_plane = prev_y * pos.y < 0.0; // sign changed
        let near_plane = pos.y.abs() < DISK_THICKNESS;

        if crossed_plane || near_plane {
            // Cylindrical radius: distance from singularity in the XZ plane,
            // ignoring the y component. This tells us WHERE on the disk we hit.
            let disk_r = (pos.x * pos.x + pos.z * pos.z).sqrt();

            if disk_r >= DISK_INNER_RADIUS && disk_r <= DISK_OUTER_RADIUS {
                return RayResult::DiskHit {
                    hit_pos: pos,
                    disk_radius: disk_r,
                };
            }
        }

        // --- Early escape ---
        // If the ray is well beyond the disk (r > 40M) and heading outward
        // (position · direction > 0), gravitational deflection is negligible.
        // The acceleration scales as 1/r⁵, so at r = 40 it's ~3×10⁻⁸ —
        // the ray will travel in a straight line from here.
        //
        // This is the single biggest performance optimization: most rays in
        // the scene are far from the black hole and escape within a few
        // steps. Without this check, they waste hundreds of steps computing
        // near-zero deflections.
        if r > DISK_OUTER_RADIUS + 10.0 && pos.dot(dir) > 0.0 {
            return RayResult::Escaped {
                final_direction: dir,
            };
        }

        // --- Schwarzschild geodesic acceleration ---
        //
        // The exact acceleration for a photon in Schwarzschild spacetime:
        //     a = -3M · h² / r⁵ · x
        //
        // where h = |x × v| is the angular momentum.
        //
        // The h² dependence is crucial: it means the bending depends on
        // the photon's angular momentum, not just distance. A radial photon
        // (aimed straight at or away from the hole) has h = 0 and feels
        // no deflection — correct in GR. A photon with large angular momentum
        // (grazing pass) gets bent strongly.
        //
        // The 1/r⁵ falloff (vs Newtonian 1/r²) means lensing is concentrated
        // very close to the black hole, producing the sharp photon ring
        // visible in real black hole images.
        let h_vec = pos.cross(dir);
        let h_sq = h_vec.length_squared();
        let accel = pos * (-3.0 * BH_MASS * h_sq / (r_sq * r_sq * r));

        // Update velocity with the geodesic acceleration, then renormalize.
        // Renormalizing keeps the direction as a unit vector — without this,
        // the magnitude would drift over many steps, causing numerical errors.
        // (In GR terms, we're keeping the photon on the null geodesic.)
        dir = (dir + accel * STEP_SIZE).normalize();
    }

    // Survived all steps without absorption or disk hit — the ray escaped.
    RayResult::Escaped {
        final_direction: dir,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ray_straight_at_singularity_is_absorbed() {
        // A ray aimed directly at the black hole from above the disk plane
        // should be absorbed (fall past the event horizon).
        let camera = Vec3::new(0.0, 10.0, 40.0);
        let dir = (SINGULARITY - camera).normalize();
        let result = march_ray(camera, dir);
        assert!(matches!(result, RayResult::Absorbed { .. }));
    }

    #[test]
    fn test_ray_away_from_singularity_escapes() {
        // A ray pointing directly away should escape without bending.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let dir = Vec3::new(0.0, 0.0, 1.0); // pointing away
        let result = march_ray(camera, dir);
        assert!(matches!(result, RayResult::Escaped { .. }));
    }

    #[test]
    fn test_radial_photon_undeflected() {
        // A photon aimed radially (h = 0) should travel in a straight line.
        // This is a key property of the Schwarzschild geodesic: radial
        // photons have zero angular momentum and zero transverse acceleration.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let dir = Vec3::new(0.0, 0.0, 1.0); // radial, away from origin
        let result = march_ray(camera, dir);
        if let RayResult::Escaped { final_direction } = result {
            let dot = dir.dot(final_direction);
            assert!(
                dot > 0.999,
                "Radial photon should not be deflected, dot = {}",
                dot
            );
        }
    }

    #[test]
    fn test_ray_grazing_is_bent() {
        // A near-miss ray should be deflected, proving lensing works.
        // We offset in y to avoid the disk plane.
        let camera = Vec3::new(0.0, 10.0, 50.0);
        let dir = Vec3::new(0.0, -0.15, -1.0).normalize();
        let result = march_ray(camera, dir);

        match result {
            RayResult::Escaped { final_direction } => {
                let dot = dir.dot(final_direction);
                assert!(
                    dot < 0.99,
                    "Grazing ray should be deflected (dot = {})",
                    dot
                );
            }
            // Close rays might get captured or hit the disk — that's fine.
            RayResult::Absorbed { .. } | RayResult::DiskHit { .. } => {}
        }
    }

    #[test]
    fn test_disk_hit_from_above() {
        // A ray fired from above the disk, aimed straight down at a point
        // within the disk radius. At r = 15 (midway between 6 and 30),
        // lensing is weak enough that the ray hits the disk plane cleanly.
        let camera = Vec3::new(15.0, 5.0, 0.0);
        let dir = Vec3::new(0.0, -1.0, 0.0);
        let result = march_ray(camera, dir);
        assert!(
            matches!(result, RayResult::DiskHit { .. }),
            "Ray aimed down into disk should hit it, got {:?}",
            result
        );
    }

    #[test]
    fn test_no_disk_hit_outside_radius() {
        // A ray aimed down but far from the disk radii should not hit.
        let camera = Vec3::new(50.0, 10.0, 0.0); // way outside outer radius
        let dir = Vec3::new(0.0, -1.0, 0.0);
        let result = march_ray(camera, dir);
        assert!(
            !matches!(result, RayResult::DiskHit { .. }),
            "Ray outside disk radius shouldn't hit disk"
        );
    }

    #[test]
    fn test_constants_are_physical() {
        // Verify the relationships between physical constants.
        assert!((EVENT_HORIZON_RADIUS - 2.0 * BH_MASS).abs() < 1e-10);
        assert!((PHOTON_SPHERE_RADIUS - 3.0 * BH_MASS).abs() < 1e-10);
        assert!((DISK_INNER_RADIUS - 6.0 * BH_MASS).abs() < 1e-10);
        assert!(DISK_OUTER_RADIUS > DISK_INNER_RADIUS);
    }
}