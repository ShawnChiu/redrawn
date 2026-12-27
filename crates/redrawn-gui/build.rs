include!("../../assets/icon.rs");

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    embed_icon(&std::path::Path::new(&dir).join("../../assets"));
}
