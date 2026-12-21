//! The constant part of a linear form.
//!
//! The offsets of register values are unbounded in the reference (Python ints that are never reduced): `add rax, rax` doubles the
//! offset in every iteration, so no fixed width holds them. They are only ever added, multiplied by a scale, and compared; an
//! address uses the offset modulo 2^64. An offset is therefore stored as its residues modulo 2^64 and modulo the prime
//! `P` = 2^64 - 1469. Both are exact under addition and multiplication, and two offsets are equal if and only if both residues are,
//! as long as they differ by less than 2^64 * P (about 2^128). Beyond that, two different offsets would only be taken for equal if
//! their difference were a multiple of 2^64 * P. `P` is a safe prime, so that doubling has a period of at least (P - 1) / 2
//! iterations: no loop that scales or doubles a value comes back to an earlier residue.

/// a safe prime: `(P - 1) / 2` is prime too
const P: u64 = 0u64.wrapping_sub(1469);

/// An unbounded integer (see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct Offset {
    /// modulo 2^64
    low: u64,
    /// modulo `P`
    residue: u64,
}

#[inline]
fn add_mod(a: u64, b: u64) -> u64 {
    let (s, carry) = a.overflowing_add(b);
    // a + b < 2 * P: subtract P once if the sum is at least P
    if carry || s >= P {
        s.wrapping_sub(P)
    } else {
        s
    }
}

#[inline]
fn neg_mod(a: u64) -> u64 {
    if a == 0 {
        0
    } else {
        P - a
    }
}

impl Offset {
    pub const ZERO: Offset = Offset { low: 0, residue: 0 };

    #[inline]
    pub fn new(x: i64) -> Offset {
        // (|x| <= 2^63 < P)
        let magnitude = x.unsigned_abs();
        Offset { low: x as u64, residue: if x < 0 { neg_mod(magnitude) } else { magnitude } }
    }

    #[inline]
    pub fn add(self, o: Offset) -> Offset {
        Offset { low: self.low.wrapping_add(o.low), residue: add_mod(self.residue, o.residue) }
    }

    #[inline]
    pub fn mul(self, factor: i64) -> Offset {
        match factor {
            1 => self,
            2 => self.add(self),
            -1 => Offset { low: self.low.wrapping_neg(), residue: neg_mod(self.residue) },
            4 => self.mul(2).mul(2),
            8 => self.mul(4).mul(2),
            _ => {
                let f = Offset::new(factor);
                Offset { low: self.low.wrapping_mul(f.low), residue: ((self.residue as u128 * f.residue as u128) % P as u128) as u64 }
            }
        }
    }

    #[inline]
    pub fn is_zero(self) -> bool {
        self == Offset::ZERO
    }

    /// `offset % 2**64`
    #[inline]
    pub fn mod_2_64(self) -> u64 {
        self.low
    }

    /// `offset % 2**32`
    #[inline]
    pub fn mod_2_32(self) -> i64 {
        (self.low & 0xffff_ffff) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pow_mod(mut a: u64, mut e: u64, m: u64) -> u64 {
        let mut r = 1u64;
        while e != 0 {
            if e & 1 != 0 {
                r = (r as u128 * a as u128 % m as u128) as u64;
            }
            a = (a as u128 * a as u128 % m as u128) as u64;
            e >>= 1;
        }
        r
    }

    /// Miller-Rabin with the bases that decide it for every 64-bit number
    fn is_prime(n: u64) -> bool {
        const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
        if BASES.iter().any(|b| n % b == 0) {
            return BASES.contains(&n);
        }
        let s = (n - 1).trailing_zeros();
        BASES.iter().all(|&b| {
            let mut x = pow_mod(b, (n - 1) >> s, n);
            x == 1 || x == n - 1 || (1..s).any(|_| {
                x = (x as u128 * x as u128 % n as u128) as u64;
                x == n - 1
            })
        })
    }

    #[test]
    fn the_modulus_is_a_safe_prime() {
        assert_eq!(P, 18446744073709550147);
        assert!(is_prime(P) && is_prime((P - 1) / 2));
        assert!(!is_prime(P - 2) || !is_prime((P - 3) / 2));
    }

    #[test]
    fn residues_are_those_of_the_integer() {
        let of = |x: i128| Offset { low: x as u64, residue: x.rem_euclid(P as i128) as u64 };
        let values = [0, 1, -1, 2, 7, -8, 1 << 31, -(1 << 31), 1 << 32, i64::MAX, i64::MIN, i64::MIN + 1, 1468, 1469, -1469, 0x7ffff_ffff_1234];
        for a in values {
            assert_eq!(Offset::new(a), of(a as i128));
            for b in values {
                let sum = Offset::new(a).add(Offset::new(b));
                assert_eq!(sum, of(a as i128 + b as i128), "{a} + {b}");
                for f in [1, 2, 4, 8, -1, 3, -5, 1 << 20] {
                    assert_eq!(sum.mul(f), of((a as i128 + b as i128) * f as i128), "({a} + {b}) * {f}");
                }
            }
        }
    }

    #[test]
    fn a_wrapped_sum_is_not_the_small_number() {
        // 2^64 - 1 is not -1, and 2^64 is not 0, for a key that holds the offset itself; as addresses they are the same
        let max = Offset::new(i64::MAX).mul(2).add(Offset::new(1));
        assert_ne!(max, Offset::new(-1));
        assert_eq!(max.mod_2_64(), Offset::new(-1).mod_2_64());
        let two_64 = max.add(Offset::new(1));
        assert!(!two_64.is_zero() && two_64.mod_2_64() == 0);
        // a value that doubles forever never repeats, although its low 64 bits are 0 after 64 iterations
        let mut seen = std::collections::HashSet::new();
        let mut x = Offset::new(3);
        for _ in 0..10_000 {
            assert!(seen.insert(x));
            x = x.mul(2);
        }
        assert_eq!(x.mod_2_64(), 0);
    }
}
