//! How the fuzzer's raw bytes become inputs. The Python twins (rust/equiv/fuzz/py/) decode the
//! SAME way, byte for byte: see rust/equiv/fuzz/README.md for the written rule. If the two
//! decoders ever disagree the fuzzer reports a false difference, so keep them boring.

/// `n` bytes starting at `at`, zero-padded when the input is short.
pub fn take<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    let mut out = [0u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = b.get(at + i).copied().unwrap_or(0);
    }
    out
}

/// A court point from the input (3 modes, chosen by the first byte).
pub fn court_point(b: &[u8]) -> (f64, f64) {
    match b.first().copied().unwrap_or(0) % 3 {
        0 => (
            f64::from_le_bytes(take::<8>(b, 1)),
            f64::from_le_bytes(take::<8>(b, 9)),
        ),
        mode => {
            let u = u32::from_le_bytes(take::<4>(b, 1)) as f64;
            let v = u32::from_le_bytes(take::<4>(b, 5)) as f64;
            let mut x = u / 4294967295.0 * 50.0;
            let mut y = v / 4294967295.0 * 47.0;
            if mode == 2 {
                // a few floats either way: the edges are where ports disagree
                let dx = (take::<1>(b, 9)[0] as i8 / 8) as i64;
                let dy = (take::<1>(b, 10)[0] as i8 / 8) as i64;
                x = f64::from_bits((x.to_bits() as i64).wrapping_add(dx) as u64);
                y = f64::from_bits((y.to_bits() as i64).wrapping_add(dy) as u64);
            }
            (x, y)
        }
    }
}

/// Text from the input: every 3 bytes make one code point (value mod 0x110000), at most 64.
pub fn code_points(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(3)
        .take(64)
        .map(|c| (c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16) % 0x110000)
        .collect()
}

pub fn hex_cps(cps: &[u32]) -> String {
    cps.iter().map(|c| format!("{c:x}")).collect::<Vec<_>>().join(",")
}

/// A float as bits in hex, with every NaN written the same way.
pub fn float_text(v: f64) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else {
        format!("{:016x}", v.to_bits())
    }
}
