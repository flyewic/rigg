//! Repository automation: `cargo run -p xtask -- <command>`.

#![forbid(unsafe_code)]

mod check;
mod deps;
mod fixes;

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};

const USAGE: &str = "\
usage: cargo run -p xtask -- <command>

commands:
  check    run fmt, crate layering, fixes check, clippy (-D warnings), and workspace tests
  deps     enforce unidirectional crate layering
  fixes    validate committed game fix recipes under fixes/*.toml";

fn main() -> Result<()> {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    let root = manifest_dir
        .parent()
        .context("xtask must live one level below the workspace root")?;
    std::env::set_current_dir(root)?;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["check"] => check::run(),
        ["deps"] => deps::run(),
        ["fixes"] => fixes::run(),
        _ => bail!("{USAGE}"),
    }
}
