//! Python's `math.hypot` for two arguments, bit for bit.
//!
//! Why this exists: the system `hypot` (Rust's `f64::hypot`) and CPython's `math.hypot`
//! can differ in the last bit. At the exact edge of the three-point arc that decides
//! which side of the line a shot is on, so the two languages would classify the same
//! point differently. The recorded court file had 5 such points. This is a port of
//! `vector_norm` and its helpers from CPython 3.14 `Modules/mathmodule.c`, which computes
//! as if in doubled precision and then applies a square-root correction.

#[derive(Clone, Copy)]
struct DoubleLength {
    hi: f64,
    lo: f64,
}

/// Algorithm 1.1 (compensated sum of two numbers, |a| >= |b|).
fn dl_fast_sum(a: f64, b: f64) -> DoubleLength {
    let x = a + b;
    let y = (a - x) + b;
    DoubleLength { hi: x, lo: y }
}

/// Algorithm 3.5 (error-free product), with a true fused multiply-add as CPython uses.
fn dl_mul(x: f64, y: f64) -> DoubleLength {
    let z = x * y;
    let zz = x.mul_add(y, -z);
    DoubleLength { hi: z, lo: zz }
}

/// `frexp`: (m, e) with x == m * 2**e and 0.5 <= |m| < 1, for finite non-zero x.
fn frexp(x: f64) -> (f64, i32) {
    let (x, bias) = if x.abs() < f64::MIN_POSITIVE {
        (x * (1u64 << 54) as f64, -54) // subnormal: lift into the normal range first
    } else {
        (x, 0)
    };
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i32 - 1022;
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (m, e + bias)
}

/// `ldexp(1.0, k)` for k in -1074..=1023.
fn pow2(k: i32) -> f64 {
    if k >= -1022 {
        f64::from_bits(((k + 1023) as u64) << 52)
    } else {
        f64::from_bits(1u64 << (k + 1074))
    }
}

fn vector_norm(vec: [f64; 2], max: f64, found_nan: bool) -> f64 {
    if max.is_infinite() {
        return max;
    }
    if found_nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return max;
    }
    let (_, max_e) = frexp(max);
    if max_e < -1023 {
        // subnormals: scale up to normal numbers, compute, scale back
        let scaled = [vec[0] / f64::MIN_POSITIVE, vec[1] / f64::MIN_POSITIVE];
        return f64::MIN_POSITIVE * vector_norm(scaled, max / f64::MIN_POSITIVE, found_nan);
    }
    let scale = pow2(-max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0f64, 0.0f64, 0.0f64);
    for v in vec {
        let x = v * scale; // lossless scaling
        let pr = dl_mul(x, x); // lossless squaring
        let sm = dl_fast_sum(csum, pr.hi); // lossless addition
        csum = sm.hi;
        frac1 += pr.lo;
        frac2 += sm.lo;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let pr = dl_mul(-h, h);
    let sm = dl_fast_sum(csum, pr.hi);
    csum = sm.hi;
    frac1 += pr.lo;
    frac2 += sm.lo;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h); // differential correction
    h / scale
}

/// `math.hypot(a, b)`.
pub fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let mut max = 0.0f64;
    for x in [a, b] {
        if x > max {
            max = x;
        }
    }
    vector_norm([a, b], max, a.is_nan() || b.is_nan())
}

#[cfg(test)]
mod tests {
    use super::{hypot, repr};

    #[test]
    fn repr_of_non_finite_numbers_is_python_text_not_a_panic() {
        assert_eq!(repr(f64::NAN), "nan");
        assert_eq!(repr(f64::INFINITY), "inf");
        assert_eq!(repr(f64::NEG_INFINITY), "-inf");
    }

    // Values taken from Python 3.14: math.hypot(3, 4) etc. The bigger comparison against
    // Python is the Hypothesis test in rust/equiv.
    #[test]
    fn known_values() {
        assert_eq!(hypot(3.0, 4.0), 5.0);
        assert_eq!(hypot(0.0, 0.0), 0.0);
        assert_eq!(hypot(f64::INFINITY, f64::NAN), f64::INFINITY);
        assert!(hypot(f64::NAN, 1.0).is_nan());
        // the arc-edge case where the system hypot differs from Python's
        assert_eq!(hypot(4.4318966601195795 - 25.0, 17.125 - 5.25), 23.75);
    }
}

/// Python's `repr(float)` (and so what `json.dumps` writes): the shortest text that reads back as
/// the same number, in fixed notation for exponents from -4 to 15 and scientific (`1e-05`) beyond.
/// NaN and infinity read `nan`, `inf`, `-inf` as in Python (they have no JSON form: see `out.rs`).
pub fn repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let mut sci = format!("{:e}", f.abs()); // shortest digits, e.g. "1.5e-7"
    // When two texts of that length read back as the number, Python takes the nearer one, and the even one on a
    // tie (562949953421312.25 is "...312.2"): that is what rounding to the same number of digits gives.
    let count = sci.split('e').next().unwrap().chars().filter(char::is_ascii_digit).count();
    let rounded = format!("{:.*e}", count - 1, f.abs());
    if rounded.parse::<f64>() == Ok(f.abs()) {
        sci = rounded;
    }
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let sign = if f < 0.0 { "-" } else { "" };
    let body = if (-4..16).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            if digits.len() <= int_len {
                format!("{}{}.0", digits, "0".repeat(int_len - digits.len()))
            } else {
                format!("{}.{}", &digits[..int_len], &digits[int_len..])
            }
        } else {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        }
    } else {
        let frac = if digits.len() > 1 { format!(".{}", &digits[1..]) } else { String::new() };
        format!("{}{}e{}{:02}", &digits[..1], frac, if exp < 0 { '-' } else { '+' }, exp.abs())
    };
    format!("{sign}{body}")
}
