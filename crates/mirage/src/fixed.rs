//! Q16.16 fixed point. Floats can round differently between machines, and one
//! different bit is enough to split two peers into two different matches.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

const SHIFT: u32 = 16;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash, Debug)]
pub struct Fx(i32);

impl Fx {
    pub const ZERO: Fx = Fx(0);
    pub const ONE: Fx = Fx(1 << SHIFT);

    pub const fn from_int(n: i32) -> Fx {
        Fx(n << SHIFT)
    }

    pub const fn from_ratio(n: i32, d: i32) -> Fx {
        Fx((((n as i64) << SHIFT) / d as i64) as i32)
    }

    pub const fn from_raw(raw: i32) -> Fx {
        Fx(raw)
    }

    pub const fn raw(self) -> i32 {
        self.0
    }

    pub fn to_f32(self) -> f32 {
        self.0 as f32 / Fx::ONE.0 as f32
    }

    pub const fn abs(self) -> Fx {
        Fx(self.0.wrapping_abs())
    }

    /// Square root, rounded down. Negative values give zero.
    pub fn sqrt(self) -> Fx {
        if self.0 <= 0 {
            return Fx::ZERO;
        }
        Fx(isqrt((self.0 as u64) << SHIFT) as i32)
    }
}

fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << (n.ilog2() / 2 + 1);
    loop {
        let next = (x + n / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

// Wrapping keeps debug and release builds bit-identical if a value ever overflows.
impl Add for Fx {
    type Output = Fx;
    fn add(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_add(o.0))
    }
}

impl Sub for Fx {
    type Output = Fx;
    fn sub(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_sub(o.0))
    }
}

impl Mul for Fx {
    type Output = Fx;
    fn mul(self, o: Fx) -> Fx {
        Fx(((self.0 as i64 * o.0 as i64) >> SHIFT) as i32)
    }
}

impl Div for Fx {
    type Output = Fx;
    fn div(self, o: Fx) -> Fx {
        Fx((((self.0 as i64) << SHIFT) / o.0 as i64) as i32)
    }
}

impl Neg for Fx {
    type Output = Fx;
    fn neg(self) -> Fx {
        Fx(self.0.wrapping_neg())
    }
}

impl AddAssign for Fx {
    fn add_assign(&mut self, o: Fx) {
        *self = *self + o;
    }
}

impl SubAssign for Fx {
    fn sub_assign(&mut self, o: Fx) {
        *self = *self - o;
    }
}

impl MulAssign for Fx {
    fn mul_assign(&mut self, o: Fx) {
        *self = *self * o;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Hash, Debug)]
pub struct V2 {
    pub x: Fx,
    pub y: Fx,
}

impl V2 {
    pub const ZERO: V2 = V2 {
        x: Fx::ZERO,
        y: Fx::ZERO,
    };

    pub const fn new(x: Fx, y: Fx) -> V2 {
        V2 { x, y }
    }

    pub fn dot(self, o: V2) -> Fx {
        self.x * o.x + self.y * o.y
    }

    /// Squared length in Q32.32. Field-sized vectors squared don't fit in Q16.16.
    pub fn len_sq_raw(self) -> i64 {
        let (x, y) = (self.x.raw() as i64, self.y.raw() as i64);
        x * x + y * y
    }

    pub fn len(self) -> Fx {
        Fx::from_raw(isqrt(self.len_sq_raw() as u64) as i32)
    }

    pub fn normalized(self) -> V2 {
        let len = self.len();
        if len == Fx::ZERO {
            return V2::ZERO;
        }
        V2::new(self.x / len, self.y / len)
    }

    pub fn clamp_len(self, max: Fx) -> V2 {
        if self.len() > max {
            self.normalized() * max
        } else {
            self
        }
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
}

impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        V2::new(-self.x, -self.y)
    }
}

impl Mul<Fx> for V2 {
    type Output = V2;
    fn mul(self, k: Fx) -> V2 {
        V2::new(self.x * k, self.y * k)
    }
}

impl AddAssign for V2 {
    fn add_assign(&mut self, o: V2) {
        *self = *self + o;
    }
}

impl SubAssign for V2 {
    fn sub_assign(&mut self, o: V2) {
        *self = *self - o;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqrt_is_exact_on_squares_and_rounds_down() {
        for n in 0..180 {
            assert_eq!(Fx::from_int(n * n).sqrt(), Fx::from_int(n));
        }
        let two = Fx::from_int(2).sqrt();
        assert!(two * two <= Fx::from_int(2));
        assert_eq!(Fx::from_int(-4).sqrt(), Fx::ZERO);
    }

    #[test]
    fn long_vectors_do_not_overflow() {
        let v = V2::new(Fx::from_int(960), Fx::from_int(-540));
        assert!((v.len().to_f32() - 1101.45).abs() < 0.01);
        assert!((v.normalized().len().to_f32() - 1.0).abs() < 0.001);
        assert_eq!(V2::ZERO.normalized(), V2::ZERO);
    }
}
