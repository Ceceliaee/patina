mod candidate;
mod intake;
mod nsis;
mod windows;

use std::{error::Error, path::Path};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    match args.split_first() {
        Some((action, rest)) if action == "candidate" && rest.is_empty() => candidate::run(root),
        Some((action, rest)) if action == "intake" => intake::run(root, rest),
        Some((action, [])) if action == "staged" => intake::staged(root),
        Some((action, [])) if action == "setup-nsis" && cfg!(windows) => nsis::install(),
        Some((action, [suite])) if action == "windows" && cfg!(windows) => windows::run(root, suite),
        _ => Err("Usage: cargo xtask ci candidate | intake [options] | staged | setup-nsis | windows <resources|lifecycle>".into()),
    }
}
