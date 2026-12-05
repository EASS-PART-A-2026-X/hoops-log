use hoops_core::{names, text};
use hoops_fuzz_targets::{code_points, hex_cps};

fn main() {
    crossfuzz::fuzz(
        |input| {
            let cps = code_points(input);
            let printable = text::printable_text(&cps).err().map_or("ok", |e| e.message());
            let valid = names::valid_username(&cps).map_or("none".to_string(), |v| hex_cps(&v));
            let out = format!(
                "printable={printable}\ncasefold={}\nkey={}\nstrip={}\nvalid={valid}\ncommon={}",
                hex_cps(&names::casefold(&cps)),
                hex_cps(&names::username_key(&cps)),
                hex_cps(text::py_strip(&cps)),
                u8::from(names::is_common_password(&cps)),
            );
            Ok(out.into_bytes())
        },
        Default::default(),
    );
}
