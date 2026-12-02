use super::{Syntax, decoded, markup};
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    path::{Component, Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output.stdout)
}

pub(super) struct Tree {
    root: PathBuf,
    revision: String,
    paths: HashSet<PathBuf>,
    directories: HashSet<PathBuf>,
    references: HashMap<String, HashMap<String, usize>>,
    anchors: HashMap<PathBuf, HashSet<String>>,
}

impl Tree {
    pub(super) fn new(root: &Path, base: &str) -> Result<Self> {
        let revision = String::from_utf8(git(
            root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{base}^{{tree}}"),
            ],
        )?)?;
        let revision = revision.trim().to_owned();
        let bytes = git(root, &["ls-tree", "-r", "-z", "--name-only", &revision])?;
        let paths: HashSet<_> = std::str::from_utf8(&bytes)?
            .split_terminator('\0')
            .map(PathBuf::from)
            .collect();
        let directories = paths
            .iter()
            .flat_map(|path| path.ancestors().skip(1).map(Path::to_owned))
            .collect();
        Ok(Self {
            root: root.to_owned(),
            revision,
            paths,
            directories,
            references: HashMap::new(),
            anchors: HashMap::new(),
        })
    }

    fn blob(&self, path: &Path) -> Result<Vec<u8>> {
        let name = path
            .to_str()
            .ok_or("Non-UTF-8 repository path")?
            .replace('\\', "/");
        git(
            &self.root,
            &["cat-file", "blob", &format!("{}:{name}", self.revision)],
        )
    }

    pub(super) fn already_broken(
        &mut self,
        file: &str,
        raw: &str,
        occurrence: usize,
        grammar: &Syntax,
    ) -> Result<bool> {
        if !self.paths.contains(Path::new(file)) {
            return Ok(false);
        }
        if !self.references.contains_key(file) {
            let source = String::from_utf8(self.blob(Path::new(file))?)?;
            let visible = markup(&source);
            let mut counts = HashMap::new();
            for (_, link) in grammar.links(&visible.links) {
                *counts.entry(link.to_owned()).or_insert(0) += 1;
            }
            self.references.insert(file.to_owned(), counts);
        }
        if self.references[file].get(raw).copied().unwrap_or(0) < occurrence {
            return Ok(false);
        }
        let (dest, anchor) = raw.split_once('#').unwrap_or((raw, ""));
        let (Ok(relative), Ok(anchor)) = (
            decoded(dest.split('?').next().unwrap_or("")),
            decoded(anchor),
        ) else {
            return Ok(true);
        };
        let mut path = PathBuf::from(file);
        if !relative.is_empty() {
            path.pop();
            for component in Path::new(&relative).components() {
                match component {
                    Component::Normal(name) => path.push(name),
                    Component::CurDir => (),
                    Component::ParentDir if path.pop() => (),
                    _ => return Ok(true),
                }
            }
        }
        if !self.paths.contains(&path) {
            return Ok(!self.directories.contains(&path) || !anchor.is_empty());
        }
        if anchor.is_empty() {
            return Ok(false);
        }
        if !self.anchors.contains_key(&path) {
            let blob = self.blob(&path)?;
            let anchors = std::str::from_utf8(&blob)
                .ok()
                .map(|s| grammar.anchors(&markup(s).anchors))
                .unwrap_or_default();
            self.anchors.insert(path.clone(), anchors);
        }
        Ok(!self.anchors[&path].contains(&anchor.to_lowercase()))
    }
}
