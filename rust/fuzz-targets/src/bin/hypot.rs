use hoops_core::pyfloat;
use hoops_fuzz_targets::{float_text, take};

fn main() {
    crossfuzz::fuzz(
        |input| {
            let a = f64::from_le_bytes(take::<8>(input, 0));
            let b = f64::from_le_bytes(take::<8>(input, 8));
            Ok(float_text(pyfloat::hypot(a, b)).into_bytes())
        },
        Default::default(),
    );
}
