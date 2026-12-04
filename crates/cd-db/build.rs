use std::{env, fs, path::Path};

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("overlays");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .expect("overlays directory")
        .map(|entry| entry.expect("overlay entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    let items: String = paths
        .iter()
        .map(|path| format!("    include_str!({:?}),\n", path.display().to_string()))
        .collect();
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("bundled_overlays.rs");
    fs::write(out, format!("&[\n{items}]\n")).expect("write bundled overlay list");
}
