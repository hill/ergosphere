// ---------------------------------------------------------------------------
// Accretion disk physics — redshift and flux
//
// The accretion disk glows because infalling gas converts gravitational
// potential energy into thermal radiation. How bright each point appears
// depends on two things:
//
//   1. Intrinsic flux — how much energy the gas actually emits (set by
//      how deep it is in the gravitational well)
//   2. Redshift — how that light is shifted as it travels to the observer
//      (gravitational redshift + Doppler shift from disk rotation)
//
// The observed flux combines both: F_obs = F_intrinsic / (1+z)⁴
//
// The formulas here come from two landmark papers:
//   - Luminet (1979): "Image of a spherical black hole with thin accretion disk"
//   - Page & Thorne (1974): "Disk-Accretion onto a Black Hole"
// ---------------------------------------------------------------------------

use crate::vec3::Vec3;
use crate::physics::BH_MASS;

// ---------------------------------------------------------------------------
// Gravitational + Doppler redshift
//
// The redshift factor (1+z) combines two effects:
//
// 1. Gravitational redshift: light climbing out of a gravity well loses
//    energy. At radius r from a mass M, the factor is 1/√(1 - 3M/r).
//    This diverges at r = 3M (the photon sphere) — photons from there
//    are infinitely redshifted.
//
// 2. Doppler shift: the disk rotates, so matter on one side approaches
//    the observer (blueshift) and the other side recedes (redshift).
//    The Keplerian angular velocity is Ω = √(M/r³), and the projected
//    velocity toward the observer is Ω · b · sin(θ₀) · sin(α), where
//    b is the impact parameter, θ₀ is the observer's inclination, and
//    α is the azimuthal angle on the disk.
//
// Full formula from Luminet (1979):
//
//   (1+z) = (1 + √(M/r³) · b · sin(incl) · sin(α)) / √(1 - 3M/r)
//
// For our raytracer, we compute the Doppler part geometrically from the
// disk velocity direction and the camera direction, which is equivalent
// and works from any camera position (not just the observer plane).
// ---------------------------------------------------------------------------

/// Compute the redshift factor (1+z) for a point on the accretion disk.
///
/// Combines gravitational redshift (light losing energy climbing out of
/// the gravity well) with Doppler shift (disk rotation toward/away from
/// the observer).
///
/// Returns the factor (1+z):
///   - (1+z) > 1 → redshift (light lost energy — receding side)
///   - (1+z) < 1 → blueshift (light gained energy — approaching side)
///   - (1+z) = 1 → no shift
pub fn redshift_factor(hit_pos: Vec3, disk_radius: f64, camera_pos: Vec3) -> f64 {
    // Gravitational redshift: 1/√(1 - 3M/r)
    // At the ISCO (r = 6M), this is 1/√(1 - 0.5) = 1/√0.5 ≈ 1.414
    // At r = 30M, this is 1/√(1 - 0.1) ≈ 1.054 (much weaker)
    let grav_factor = 1.0 / (1.0 - 3.0 * BH_MASS / disk_radius).max(0.01).sqrt();

    // Doppler shift from disk rotation.
    // The disk rotates counter-clockwise in the XZ plane (as seen from +y).
    // At any point (x, 0, z), the orbital velocity direction is (-z, 0, x)
    // (tangent to the circular orbit).
    //
    // The Keplerian orbital speed at radius r is v = √(M/r) in natural units.
    // (This comes from balancing gravitational attraction with centripetal force.)
    let orbital_speed = (BH_MASS / disk_radius).sqrt();
    let velocity_dir = Vec3::new(-hit_pos.z, 0.0, hit_pos.x).normalize();

    // Project the velocity onto the camera direction to get the Doppler shift.
    // Positive projection = approaching = blueshift (1+z < 1)
    // Negative projection = receding = redshift (1+z > 1)
    let to_camera = (camera_pos - hit_pos).normalize();
    let doppler = velocity_dir.dot(to_camera) * orbital_speed;

    // Combine: (1+z) = (1 - v_projected) * gravitational_factor
    // The sign convention: approaching (positive dot) reduces (1+z),
    // receding (negative dot) increases it.
    (1.0 - doppler) * grav_factor
}

// ---------------------------------------------------------------------------
// Intrinsic flux — Page & Thorne (1974)
//
// The intrinsic bolometric flux emitted by the accretion disk at radius r
// is given by the Page & Thorne formula for a Schwarzschild black hole:
//
//   F_s = (3MṀ) / (8π(r*-3)r*^(5/2)) × [√r* - √6 + (√3/2)·ln(A)]
//
// where r* = r/M and A = ((√r*+√3)(√6-√3)) / ((√6+√3)(√r*-√3))
//
// This peaks at r ≈ 9.55M (not at the inner edge!) because the formula
// balances two competing effects:
//   - Closer to the hole → deeper gravity well → more energy available
//   - Closer to the ISCO → less orbital energy to extract
//
// We normalize the flux to [0, 1] for rendering by dividing by the peak.
// The accretion rate Ṁ cancels out in the normalization.
// ---------------------------------------------------------------------------

/// Compute the intrinsic flux at radius r on the disk.
///
/// Uses the Page & Thorne (1974) formula for a Schwarzschild black hole.
/// Returns a value normalized to [0, 1] where 1 is the peak flux.
pub fn intrinsic_flux(disk_radius: f64) -> f64 {
    let r_star = disk_radius / BH_MASS;

    // Guard against r* ≤ 6 (at or inside the ISCO). No stable orbits exist
    // here, so there's no emission.
    if r_star <= 6.0 {
        return 0.0;
    }

    // Guard against r* = 3 (division by zero at the photon sphere).
    // Shouldn't happen since ISCO is at r* = 6, but be safe.
    if r_star <= 3.0 + 1e-6 {
        return 0.0;
    }

    // Page & Thorne flux formula (Schwarzschild, a = 0):
    //
    //   F ∝ 1 / ((r*-3) · r*^(5/2)) × [√r* - √6 + (√3/2)·ln(arg)]
    //
    // The prefactor 3MṀ/(8π) cancels when we normalize.
    let sqrt_r = r_star.sqrt();
    let sqrt_6 = 6.0_f64.sqrt();
    let sqrt_3 = 3.0_f64.sqrt();

    let log_arg = ((sqrt_r + sqrt_3) * (sqrt_6 - sqrt_3))
        / ((sqrt_6 + sqrt_3) * (sqrt_r - sqrt_3));

    // The log argument must be positive for the formula to be valid.
    if log_arg <= 0.0 {
        return 0.0;
    }

    let bracket = sqrt_r - sqrt_6 + (sqrt_3 / 2.0) * log_arg.ln();
    let flux = bracket / ((r_star - 3.0) * r_star.powf(2.5));

    // Normalize to [0, 1]. The peak flux occurs at r ≈ 9.55M.
    // Pre-computed peak value (from evaluating the formula at r* = 9.55).
    let peak_flux = intrinsic_flux_raw(9.55);
    if peak_flux <= 0.0 {
        return 0.0;
    }

    (flux / peak_flux).max(0.0)
}

/// Raw (unnormalized) flux computation — used internally to find the peak.
fn intrinsic_flux_raw(r_star: f64) -> f64 {
    if r_star <= 6.0 || r_star <= 3.0 + 1e-6 {
        return 0.0;
    }
    let sqrt_r = r_star.sqrt();
    let sqrt_6 = 6.0_f64.sqrt();
    let sqrt_3 = 3.0_f64.sqrt();
    let log_arg = ((sqrt_r + sqrt_3) * (sqrt_6 - sqrt_3))
        / ((sqrt_6 + sqrt_3) * (sqrt_r - sqrt_3));
    if log_arg <= 0.0 {
        return 0.0;
    }
    let bracket = sqrt_r - sqrt_6 + (sqrt_3 / 2.0) * log_arg.ln();
    bracket / ((r_star - 3.0) * r_star.powf(2.5))
}

/// Compute the observed flux at a disk point.
///
/// The observed flux is the intrinsic flux modified by the redshift:
///   F_obs = F_intrinsic / (1+z)⁴
///
/// The (1+z)⁴ factor accounts for:
///   - (1+z)¹ from photon energy shift
///   - (1+z)¹ from time dilation (fewer photons per second)
///   - (1+z)² from solid angle change (relativistic beaming)
///
/// This makes the approaching (blueshifted) side dramatically brighter
/// and the receding (redshifted) side much dimmer — one of the most
/// visually striking features of a black hole image.
pub fn observed_flux(disk_radius: f64, redshift: f64) -> f64 {
    let f_intrinsic = intrinsic_flux(disk_radius);
    let z_factor = redshift.max(0.01); // avoid division by zero
    (f_intrinsic / (z_factor * z_factor * z_factor * z_factor)).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redshift_approaching_is_blueshifted() {
        // Camera on +z axis, disk point at (+x, 0, 0).
        // Velocity at (x,0,0) is (0,0,x) — toward camera → blueshift.
        // (1+z) should be < 1.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let hit = Vec3::new(10.0, 0.0, 0.0);
        let z = redshift_factor(hit, 10.0, camera);
        assert!(z < 1.0, "Approaching side should be blueshifted, got 1+z = {}", z);
    }

    #[test]
    fn test_redshift_receding_is_redshifted() {
        // Opposite side: velocity points away from camera → redshift.
        // (1+z) should be > 1.
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let hit = Vec3::new(-10.0, 0.0, 0.0);
        let z = redshift_factor(hit, 10.0, camera);
        assert!(z > 1.0, "Receding side should be redshifted, got 1+z = {}", z);
    }

    #[test]
    fn test_redshift_perpendicular_near_gravitational() {
        // At a point where velocity is perpendicular to camera direction,
        // the Doppler contribution is near zero, leaving mostly gravitational
        // redshift. (1+z) should be > 1 (gravity always redshifts).
        let camera = Vec3::new(0.0, 0.0, 50.0);
        let hit = Vec3::new(0.0, 0.0, 10.0);
        let z = redshift_factor(hit, 10.0, camera);
        assert!(z > 1.0, "Gravitational redshift should dominate, got 1+z = {}", z);
    }

    #[test]
    fn test_intrinsic_flux_zero_at_isco() {
        // At the ISCO (r = 6M), the flux should be zero — the disk edge
        // is where matter starts plunging, so emission just begins.
        let f = intrinsic_flux(6.0);
        assert!(f < 0.01, "Flux at ISCO should be near zero, got {}", f);
    }

    #[test]
    fn test_intrinsic_flux_peaks_near_9_55() {
        // The Page & Thorne formula peaks at r ≈ 9.55M. The flux at the
        // peak should be close to 1.0 (our normalized maximum).
        let f_peak = intrinsic_flux(9.55);
        assert!(
            f_peak > 0.9,
            "Flux should peak near r=9.55M, got {}",
            f_peak
        );

        // Flux further out should be lower.
        let f_outer = intrinsic_flux(20.0);
        assert!(f_outer < f_peak, "Flux at r=20M should be less than peak");
    }

    #[test]
    fn test_intrinsic_flux_decreases_outward() {
        // Beyond the peak, flux should decrease with radius.
        let f_15 = intrinsic_flux(15.0);
        let f_25 = intrinsic_flux(25.0);
        assert!(
            f_15 > f_25,
            "Flux should decrease outward: f(15)={}, f(25)={}",
            f_15,
            f_25
        );
    }

    #[test]
    fn test_observed_flux_blueshift_brighter() {
        // Blueshifted side (1+z < 1) should appear brighter.
        // Redshifted side (1+z > 1) should appear dimmer.
        let f_blue = observed_flux(10.0, 0.8);   // blueshifted
        let f_red = observed_flux(10.0, 1.5);    // redshifted
        assert!(
            f_blue > f_red,
            "Blueshifted side should be brighter: blue={}, red={}",
            f_blue,
            f_red
        );
    }
}