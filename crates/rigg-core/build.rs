//! Embeds committed `fixes/*.toml` recipes into `rigg-core` at compile time.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../fixes");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let fixes_dir = manifest_dir.join("..").join("..").join("fixes");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let out_file = out_dir.join("builtin_fixes.rs");

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&fixes_dir) {
        for item in read_dir.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) == Some("toml")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                println!("cargo:rerun-if-changed={}", path.display());
                entries.push((stem.to_owned(), path));
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut lines = vec!["pub(crate) const RAW_BUILTIN_FIXES: &[(&str, &str)] = &[".to_owned()];
    for (slug, path) in entries {
        if let Ok(canonical) = fs::canonicalize(&path) {
            let path_str = canonical.to_string_lossy();
            lines.push(format!("    ({slug:?}, include_str!({path_str:?})),"));
        }
    }
    lines.push("];".to_owned());
    lines.push(String::new());

    fs::write(out_file, lines.join("\n"))
}
