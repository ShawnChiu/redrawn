// Puts redrawn.ico into the program, as icon 1. Both build scripts take this file in. The linker takes resources only as
// a .res file, which is simple enough to write here: no crate and no resource compiler is needed.
fn embed_icon(assets: &std::path::Path) {
    let file = assets.join("redrawn.ico");
    println!("cargo:rerun-if-changed={}", file.display());
    println!(
        "cargo:rerun-if-changed={}",
        assets.join("icon.rs").display()
    );
    let ico = std::fs::read(file).unwrap();
    let number = |at: usize, long: usize| {
        let bytes = ico[at..at + long].iter().rev();
        bytes.fold(0, |all, &byte| all << 8 | byte as usize)
    };
    // The kinds that Windows knows them by.
    const IMAGE: u16 = 3;
    const GROUP: u16 = 14;
    let count = number(4, 2);
    // A .res file begins with an empty entry.
    let mut res = entry(0, 0, &[]);
    // What the group says of each image is what the .ico says, with a number instead of the place in the file.
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let at = 6 + 16 * i;
        let (size, start) = (number(at + 8, 4), number(at + 12, 4));
        let id = i as u16 + 1;
        res.extend(entry(IMAGE, id, &ico[start..start + size]));
        group.extend(&ico[at..at + 12]);
        group.extend(id.to_le_bytes());
    }
    res.extend(entry(GROUP, 1, &group));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// One resource: a header of 32 bytes and the data, filled up to a multiple of four.
fn entry(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut all = vec![];
    all.extend((data.len() as u32).to_le_bytes());
    all.extend(32u32.to_le_bytes());
    // A number instead of a name is marked by 0xFFFF.
    for part in [0xFFFF, kind, 0xFFFF, id] {
        all.extend(part.to_le_bytes());
    }
    // Version, memory flags, language (none), another version and characteristics.
    all.extend([0; 16]);
    all.extend(data);
    all.resize(all.len().next_multiple_of(4), 0);
    all
}
