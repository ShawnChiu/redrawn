use std::path::Path;
use std::process::Command;

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}/app.manifest");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../../assets/redrawn.ico");
    // For the program alone: `compile` would put these into the tests as well.
    winresource::WindowsResource::new()
        .set_icon("../../assets/redrawn.ico")
        .set("ProductName", "redrawn")
        // What Windows calls the program, in the Task Manager for example.
        .set("FileDescription", "redrawn")
        .compile_for("redrawn")
        .unwrap();
    println!("cargo:rustc-env=REDRAWN_VERSION={}", version());
}

/// With the commit and its date, if Git knows them. It does not in an archive of the source.
fn version() -> String {
    // These change with every commit and every checkout. One that is not there would have Cargo build this each time.
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", file])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    match git(&["log", "-1", "--format=%h %cs"]) {
        Some(commit) => format!("{version} ({commit})"),
        None => version,
    }
}

fn git(args: &[&str]) -> Option<String> {
    let done = Command::new("git").args(args).output().ok()?;
    let said = String::from_utf8(done.stdout).ok()?;
    let said = said.trim();
    (done.status.success() && !said.is_empty()).then(|| said.into())
}
