use hoops_core::court;
use hoops_fuzz_targets::court_point;

fn main() {
    crossfuzz::fuzz(
        |input| {
            let (x, y) = court_point(input);
            let out = format!(
                "{},{},{}",
                court::zone_of(x, y).as_str(),
                court::shot_type_of(x, y).as_str(),
                u8::from(court::is_three(x, y))
            );
            Ok(out.into_bytes())
        },
        Default::default(),
    );
}
