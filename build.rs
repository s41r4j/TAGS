use std::{
    env, fs,
    path::{Path, PathBuf},
};
fn collect(root: &Path, p: &Path, out: &mut String) {
    if let Ok(entries) = fs::read_dir(p) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(root, &p, out)
            } else if p.is_file()
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| !s.starts_with('.') && s != "README.md")
            {
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let abs = fs::canonicalize(&p).unwrap();
                out.push_str(&format!(
                    "({:?}, include_bytes!({:?})),\n",
                    rel,
                    abs.to_string_lossy()
                ));
            }
        }
    }
}
fn main() {
    // Windows: the app icon and name in Explorer and the taskbar.
    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/tags.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/windows/tags.ico");
        res.set("ProductName", "Tags");
        res.set("FileDescription", "Tags");
        res.compile().expect("Windows resources");
    }
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    println!("cargo:rerun-if-changed=assets");
    let mut out = String::from("pub static EMBEDDED: &[(&str, &[u8])] = &[\n");
    if env::var_os("CARGO_FEATURE_EMBED_ASSETS").is_some() {
        collect(&root, &root, &mut out);
    }
    out.push_str("];\n");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded.rs"),
        out,
    )
    .unwrap();
}
