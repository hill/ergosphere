// ---------------------------------------------------------------------------
// Vec3 — A minimal 3D vector type
//
// Almost all graphics and physics code starts with a vector type. A 3D vector
// represents either a position (a point in space) or a direction (which way
// something is pointing/moving). We need both for raymarching.
// ---------------------------------------------------------------------------

// `#[derive(...)]` tells the Rust compiler to auto-generate implementations
// of common traits (interfaces). Here:
//   - `Debug`    → lets us print with `{:?}` for debugging
//   - `Clone`    → lets us explicitly duplicate a value with `.clone()`
//   - `Copy`     → lets the compiler implicitly copy the value (like integers do).
//                  Without `Copy`, assigning a Vec3 to another variable would
//                  *move* it, making the original unusable — Rust's ownership system!
//   - `PartialEq` → lets us compare with `==`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

// `impl` blocks attach methods and associated functions to a type.
// Think of it like adding methods to a class.
impl Vec3 {
    // `fn new(...)` is a convention in Rust for constructors.
    // This is an "associated function" (like a static method) because it
    // doesn't take `self` as a parameter. You call it as `Vec3::new(...)`.
    pub fn new(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3 { x, y, z }
    }

    // `&self` means this method borrows the Vec3 immutably — it can read
    // the fields but not modify them. This is Rust's borrowing system in action.
    //
    // The "length" (or magnitude) of a vector is its distance from the origin.
    // Computed as sqrt(x² + y² + z²) — the 3D Pythagorean theorem.
    pub fn length(&self) -> f64 {
        self.length_squared().sqrt()
    }

    // Squared length avoids the expensive sqrt() call. Useful when you only
    // need to compare distances or compute h² for the geodesic equation —
    // if you'd just square the result anyway, skip the sqrt entirely.
    pub fn length_squared(&self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    // "Normalizing" a vector means scaling it to length 1 while keeping its
    // direction. Essential for ray directions — we want direction without
    // magnitude. If the vector has zero length, we return a zero vector to
    // avoid division by zero.
    pub fn normalize(&self) -> Vec3 {
        let len = self.length();
        if len == 0.0 {
            return *self; // `*self` dereferences the borrow to get the value
        }
        Vec3 {
            x: self.x / len,
            y: self.y / len,
            z: self.z / len,
        }
    }

    // The "dot product" measures how much two vectors point in the same
    // direction. Returns a scalar (single number):
    //   - Positive → same general direction
    //   - Zero     → perpendicular
    //   - Negative → opposite directions
    //
    // We use this for lighting calculations, Doppler shift, and the geodesic
    // equation (computing angular momentum h² = |x × v|²).
    pub fn dot(&self, other: Vec3) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    // The "cross product" of two vectors produces a third vector that is
    // perpendicular to both inputs. If you point your right hand's fingers
    // along `self` and curl them toward `other`, your thumb points in the
    // direction of the cross product (the "right-hand rule").
    //
    // We use this for:
    //   - Building a camera coordinate frame (forward × up → right)
    //   - Computing angular momentum h = x × v in the geodesic equation
    pub fn cross(&self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }
}

// ---------------------------------------------------------------------------
// Operator overloading
//
// Rust lets us define what `+`, `-`, `*` mean for our types by implementing
// traits from `std::ops`. A "trait" is Rust's version of an interface.
// This lets us write `a + b` instead of verbose function calls, making the
// physics math much more readable.
// ---------------------------------------------------------------------------

// `use` imports items from other modules. `std` is Rust's standard library.
use std::ops::{Add, Mul, Neg, Sub};

impl Add for Vec3 {
    // `type Output = Vec3` tells Rust that adding two Vec3s produces a Vec3.
    // This is an "associated type" — the trait `Add` has a placeholder type
    // that each implementation fills in.
    type Output = Vec3;

    fn add(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }
}

impl Sub for Vec3 {
    type Output = Vec3;

    fn sub(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }
}

// Scalar multiplication: `vec * 2.0` scales every component.
// Note: this only works as `vec * scalar`, not `scalar * vec`.
impl Mul<f64> for Vec3 {
    type Output = Vec3;

    fn mul(self, scalar: f64) -> Vec3 {
        Vec3 {
            x: self.x * scalar,
            y: self.y * scalar,
            z: self.z * scalar,
        }
    }
}

// Negation: `-vec` flips all components. The `Neg` trait implements the
// unary minus operator. We need this for computing accelerations that
// point toward the origin: `pos * (-3.0 * ...)` can now be written
// more naturally.
impl Neg for Vec3 {
    type Output = Vec3;

    fn neg(self) -> Vec3 {
        Vec3 {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- Length ---

    #[test]
    fn test_vec3_length() {
        // Classic 3-4-5 right triangle: length should be 5
        let v = Vec3::new(3.0, 4.0, 0.0);
        assert!((v.length() - 5.0).abs() < 1e-10);
    }

    #[test]
    fn test_vec3_length_unit() {
        let v = Vec3::new(1.0, 0.0, 0.0);
        assert!((v.length() - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_vec3_length_squared() {
        let v = Vec3::new(3.0, 4.0, 0.0);
        assert!((v.length_squared() - 25.0).abs() < 1e-10);
    }

    // --- Normalize ---

    #[test]
    fn test_vec3_normalize() {
        let v = Vec3::new(3.0, 0.0, 0.0);
        let n = v.normalize();
        assert!((n.length() - 1.0).abs() < 1e-10);
        assert!((n.x - 1.0).abs() < 1e-10);
        assert!(n.y.abs() < 1e-10);
        assert!(n.z.abs() < 1e-10);
    }

    #[test]
    fn test_vec3_normalize_zero() {
        // Normalizing a zero vector should return zero, not NaN or a crash.
        let v = Vec3::new(0.0, 0.0, 0.0);
        let n = v.normalize();
        assert_eq!(n, Vec3::new(0.0, 0.0, 0.0));
    }

    // --- Dot product ---

    #[test]
    fn test_vec3_dot_parallel() {
        let v = Vec3::new(1.0, 0.0, 0.0);
        assert!((v.dot(v) - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_vec3_dot_perpendicular() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = Vec3::new(0.0, 1.0, 0.0);
        assert!(a.dot(b).abs() < 1e-10);
    }

    #[test]
    fn test_vec3_dot_opposite() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = Vec3::new(-1.0, 0.0, 0.0);
        assert!((a.dot(b) + 1.0).abs() < 1e-10);
    }

    // --- Cross product ---

    #[test]
    fn test_vec3_cross_basic() {
        let x = Vec3::new(1.0, 0.0, 0.0);
        let y = Vec3::new(0.0, 1.0, 0.0);
        let z = x.cross(y);
        assert!((z.x).abs() < 1e-10);
        assert!((z.y).abs() < 1e-10);
        assert!((z.z - 1.0).abs() < 1e-10);
    }

    // --- Operators ---

    #[test]
    fn test_vec3_add() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, 5.0, 6.0);
        assert_eq!(a + b, Vec3::new(5.0, 7.0, 9.0));
    }

    #[test]
    fn test_vec3_sub() {
        let a = Vec3::new(4.0, 5.0, 6.0);
        let b = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(a - b, Vec3::new(3.0, 3.0, 3.0));
    }

    #[test]
    fn test_vec3_mul() {
        let scaled = Vec3::new(1.0, 2.0, 3.0) * 2.0;
        assert_eq!(scaled, Vec3::new(2.0, 4.0, 6.0));
    }

    #[test]
    fn test_vec3_neg() {
        let v = Vec3::new(1.0, -2.0, 3.0);
        assert_eq!(-v, Vec3::new(-1.0, 2.0, -3.0));
    }
}