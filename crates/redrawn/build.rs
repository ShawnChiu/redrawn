fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}/app.manifest");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../../assets/redrawn.ico");
    // For the program alone: `compile` would put these into the tests as well.
    winresource::WindowsResource::new()
        .set_icon("../../assets/redrawn.ico")
        .compile_for("redrawn")
        .unwrap();
}
