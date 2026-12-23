use regex::Regex;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    error::Error,
    fs,
    path::Path,
    process::Command,
};

const ENTRY: &[&str] = &[
    "AGENTS.md",
    "README.md",
    "README.zh-CN.md",
    "CONTRIBUTING.md",
    ".github/pull_request_template.md",
];

fn top_document(file: &str) -> bool {
    file.strip_prefix("docs/")
        .is_some_and(|name| !name.contains('/') && name.ends_with(".md"))
}

pub(crate) fn web_sync_document(file: &str) -> bool {
    let Some(path) = file.strip_prefix("extensions/web-sync/") else {
        return false;
    };
    matches!(
        path,
        "AGENTS.md"
            | "README.md"
            | "README.zh-CN.md"
            | "CHANGELOG.md"
            | "PRIVACY.md"
            | "STORE_LISTING.md"
            | "store-assets/README.md"
    ) || path.starts_with("docs/") && path.ends_with(".md")
}

pub(crate) fn product_guide(file: &str) -> bool {
    matches!(
        file,
        "plugins/README.md"
            | "plugins/README.zh-CN.md"
            | "services/plugin-api/README.md"
            | "plugins/examples/counter/README.md"
            | "examples/remote-status-bridge-worker/README.md"
            | "extensions/web-sync/docs/development.md"
            | "extensions/web-sync/docs/reviewer-guide.md"
    )
}

fn selected(file: &str, archives: bool) -> bool {
    if file.starts_with("docs/archive/") || file.starts_with("extensions/web-sync/docs/archive/") {
        return archives;
    }
    !archives
        && (ENTRY.contains(&file)
            || file == "CHANGELOG.md"
            || file.starts_with("docs/")
            || product_guide(file)
            || web_sync_document(file)
            || file.starts_with(".agents/skills/") && file.ends_with(".md")
            || file == "skills/patina-cli/SKILL.md"
            || file.starts_with("skills/patina-cli/references/") && file.ends_with(".md")
            || (file.starts_with("examples/")
                || file.starts_with("plugins/")
                || file.starts_with("vendor/gpui-platform/"))
                && file.ends_with("/README.md"))
}

struct Markup {
    anchors: String,
    links: String,
}

// Keep byte offsets stable so diagnostics always refer to the original source.
fn markup(source: &str) -> Markup {
    let bytes = source.as_bytes();
    let mut anchors = bytes.to_owned();
    let mut links = bytes.to_owned();
    let mut i = 0;
    let mut inline = 0;
    let mut fence = None;
    let mut comment = false;
    while i < bytes.len() {
        if i == 0 || bytes[i - 1] == b'\n' {
            let end = source[i..].find('\n').map_or(bytes.len(), |n| i + n);
            let line = source[i..end].trim_end();
            let trimmed = line.trim_start_matches(' ');
            let first = trimmed.as_bytes().first().copied().unwrap_or(0);
            let count = trimmed.bytes().take_while(|&b| b == first).count();
            let marker =
                matches!(first, b'`' | b'~') && count >= 3 && line.len() - trimmed.len() <= 3;
            if fence.is_some() || marker && !comment && inline == 0 {
                if let Some((ch, len)) = fence {
                    if marker && first == ch && count >= len && count == trimmed.len() {
                        fence = None;
                    }
                } else {
                    fence = Some((first, count));
                }
                anchors[i..end].fill(b' ');
                links[i..end].fill(b' ');
                i = end.saturating_add(1);
                continue;
            }
        }
        if comment || inline == 0 && bytes[i..].starts_with(b"<!--") {
            let count = if comment && bytes[i..].starts_with(b"-->") {
                comment = false;
                3
            } else if !comment {
                comment = true;
                4
            } else {
                1
            };
            if bytes[i] != b'\n' {
                anchors[i..i + count].fill(b' ');
                links[i..i + count].fill(b' ');
            }
            i += count;
        } else if bytes[i] == b'`' {
            let len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            if inline == len {
                inline = 0;
            } else if inline == 0
                && bytes[i + len..]
                    .split(|&b| b != b'`')
                    .any(|s| s.len() == len)
            {
                inline = len;
            }
            links[i..i + len].fill(b' ');
            i += len;
        } else {
            if inline > 0 && bytes[i] != b'\n' {
                links[i] = b' ';
            }
            i += 1;
        }
    }
    Markup {
        anchors: String::from_utf8(anchors).unwrap(),
        links: String::from_utf8(links).unwrap(),
    }
}

struct Syntax {
    headings: Regex,
    tags: Regex,
    id: Regex,
    slug: Regex,
    markdown: Regex,
    definitions: Regex,
    attributes: Regex,
    external: Regex,
    prohibited: Regex,
    version: Regex,
}
impl Syntax {
    fn new() -> Self {
        let re = |p| Regex::new(p).unwrap();
        Self {
            headings: re(r"(?m)^#{1,6}[ \t]+([^\n]+)"),
            tags: re(r"(?is)<[a-z][^>]*>"),
            id: re(r#"(?i)<a\s+[^>]*?\bid\s*=\s*["']([^"']+)["']"#),
            slug: re(r"[^\pL\pN\pM _-]"),
            markdown: re(
                r#"!?\[[^\]]*\]\(\s*(?:<([^>\n]+)>|([^\s)]+))(?:\s+["'][^)\n]*["'])?\s*\)"#,
            ),
            definitions: re(
                r"(?m)^ {0,3}\[[^\]\n\r^][^\]\n\r]*\]:[ \t]*(?:\r?\n {0,3})?(?:<([^>\n\r]+)>|([^\s<>]+))",
            ),
            attributes: re(r#"(?i)\b(srcset|src|href)\s*=\s*["']([^"']+)["']"#),
            external: re(r"(?i)^(?:[a-z][a-z0-9+.-]*:|//)"),
            prohibited: re(
                r"(?i)浏览器控制插件|GitHub 连接器插件|browser control plugin|GitHub connector plugin",
            ),
            version: re(
                r"(?i)(?:当前(?:代码)?版本(?:为|：|:)|代码版本为|current(?:\s+code)?\s+version(?:\s+is|:))\s*`?v?\d+\.\d+\.\d+",
            ),
        }
    }

    fn anchors(&self, source: &str) -> HashSet<String> {
        let mut out: HashSet<_> = self
            .id
            .captures_iter(source)
            .map(|m| m[1].to_lowercase())
            .collect();
        let mut seen = HashMap::new();
        for m in self.headings.captures_iter(source) {
            let title = self
                .tags
                .replace_all(m[1].trim_end_matches(['#', '\r', ' ']), "")
                .to_lowercase();
            let slug = self
                .slug
                .replace_all(&title, "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-");
            if slug.is_empty() {
                continue;
            }
            let count = seen.entry(slug.clone()).or_insert(0);
            out.insert(if *count == 0 {
                slug
            } else {
                format!("{slug}-{count}")
            });
            *count += 1;
        }
        out
    }

    fn links<'a>(&self, text: &'a str) -> Vec<(usize, &'a str)> {
        let mut out: Vec<_> = [&self.markdown, &self.definitions]
            .into_iter()
            .flat_map(|pattern| pattern.captures_iter(text))
            .map(|m| {
                (
                    m.get(0).unwrap().start(),
                    m.get(1).or_else(|| m.get(2)).unwrap().as_str(),
                )
            })
            .collect();
        for tag in self.tags.find_iter(text) {
            for m in self.attributes.captures_iter(tag.as_str()) {
                let value = m.get(2).unwrap();
                let raw = value.as_str();
                let mut offset = tag.start() + value.start();
                if m[1].eq_ignore_ascii_case("srcset") && !raw.starts_with("data:") {
                    for entry in raw.split_inclusive(',') {
                        let trimmed = entry.trim_start();
                        if let Some(url) = trimmed.trim_end_matches(',').split_whitespace().next() {
                            out.push((offset + entry.len() - trimmed.len(), url));
                        }
                        offset += entry.len();
                    }
                } else {
                    out.push((offset, raw));
                }
            }
        }
        out
    }
}

fn decoded(value: &str) -> Result<String, Box<dyn Error>> {
    let mut output = Vec::with_capacity(value.len());
    let mut input = value.bytes();
    while let Some(byte) = input.next() {
        output.push(if byte == b'%' {
            let a = input
                .next()
                .and_then(|c| char::from(c).to_digit(16))
                .ok_or("Invalid URL encoding")?;
            let b = input
                .next()
                .and_then(|c| char::from(c).to_digit(16))
                .ok_or("Invalid URL encoding")?;
            (16 * a + b) as u8
        } else {
            byte
        });
    }
    Ok(String::from_utf8(output)?)
}

fn workspace_only(path: &str) -> bool {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let mut parts = path
        .split('/')
        .filter(|p| !matches!(*p, "" | "." | ".."))
        .peekable();
    parts.next_if_eq(&".agents");
    parts.any(|p| {
        matches!(
            p,
            ".agents" | "skills-lock.json" | ".secrets" | ".env" | ".dev.vars"
        )
    }) || path.strip_prefix("extensions/web-sync/").is_some_and(|p| {
        p.starts_with(".env.")
            || matches!(
                p.split('/').next(),
                Some(
                    "dist"
                        | "dist-release"
                        | "web-ext-artifacts"
                        | ".web-extension-id"
                        | "node_modules"
                )
            )
    })
}

fn absolute_link(path: &str) -> bool {
    path.starts_with(['/', '\\'])
        || path
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
        || (path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && path.as_bytes().get(1) == Some(&b':'))
}

mod baseline;

fn validate(
    root: &Path,
    files: &BTreeSet<String>,
    archives: bool,
    mut baseline: Option<&mut baseline::Tree>,
) -> Result<(), Box<dyn Error>> {
    let root = fs::canonicalize(root)?;
    let grammar = Syntax::new();
    let mut cache = HashMap::new();
    let mut errors = vec![];
    if files.iter().filter(|p| top_document(p)).count() > 10 {
        errors.push("Top-level docs limit is 10".to_owned());
    }
    for file in files.iter().filter(|p| selected(p, archives)) {
        let path = root.join(file);
        let source = fs::read_to_string(&path)?;
        let visible = markup(&source);
        let mut occurrences = HashMap::new();
        let local = file.strip_prefix("extensions/web-sync/").unwrap_or(file);
        let policy = ENTRY.contains(&local) || top_document(local);
        if policy && grammar.prohibited.is_match(&source) {
            errors.push(format!("{file}: local plugin in repository policy"));
        }
        if file == "docs/release.md" && grammar.version.is_match(&source) {
            errors.push(format!(
                "{file}: current code version belongs in Cargo.toml"
            ));
        }
        for (offset, raw) in grammar.links(&visible.links) {
            let mut check = || -> Result<(), Box<dyn Error>> {
                let (file_part, fragment) = raw.split_once('#').unwrap_or((raw, ""));
                let relative = file_part.split('?').next().unwrap_or("");
                if !archives && absolute_link(relative) {
                    return Err("use a repository-relative link".into());
                }
                if grammar.external.is_match(relative) {
                    return Ok(());
                }
                let rel = decoded(relative)?;
                let fragment = decoded(fragment)?.to_lowercase();
                if !archives && (absolute_link(&rel) || workspace_only(&rel)) {
                    return Err("use a repository-relative link to a shared file".into());
                }
                let target = if rel.is_empty() {
                    path.clone()
                } else {
                    path.parent().unwrap().join(rel)
                };
                let target = target.canonicalize().map_err(|_| "missing target")?;
                let shared = target
                    .strip_prefix(&root)
                    .map_err(|_| "target outside repository")?;
                if !archives && workspace_only(&shared.to_string_lossy()) {
                    return Err("use a repository-relative link to a shared file".into());
                }
                if !fragment.is_empty() {
                    if !cache.contains_key(&target) {
                        let text = fs::read_to_string(&target)?;
                        cache.insert(target.clone(), grammar.anchors(&markup(&text).anchors));
                    }
                    if !cache[&target].contains(&fragment) {
                        return Err("missing fragment".into());
                    }
                }
                Ok(())
            };
            if let Err(e) = check() {
                let occurrence = occurrences.entry(raw).or_insert(0);
                *occurrence += 1;
                if let Some(tree) = baseline.as_deref_mut()
                    && tree.already_broken(file, raw, *occurrence, &grammar)?
                {
                    continue;
                }
                let line = 1 + source[..offset].bytes().filter(|b| *b == b'\n').count();
                errors.push(format!("{file}:{line}: {e}: {raw}"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    Ok(())
}

pub fn run(root: &Path, archives: bool) -> Result<(), Box<dyn Error>> {
    check(root, archives, archives.then_some("HEAD"))
}

pub fn check(root: &Path, archives: bool, base: Option<&str>) -> Result<(), Box<dyn Error>> {
    let inv = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .output()?;
    if !inv.status.success() {
        return Err("git ls-files failed".into());
    }
    let mut files = BTreeSet::new();
    for path in std::str::from_utf8(&inv.stdout)?.split_terminator('\0') {
        if !archives && workspace_only(path) {
            return Err(format!("{path}: local state or build output in repository").into());
        }
        if path.ends_with(".md") && root.join(path).is_file() {
            files.insert(path.to_owned());
        }
    }
    files.extend(ENTRY.iter().map(|p| p.to_string()));
    let mut baseline = base.map(|rev| baseline::Tree::new(root, rev)).transpose()?;
    validate(root, &files, archives, baseline.as_mut())?;
    println!(
        "Documentation checks passed ({} documents).",
        files.iter().filter(|p| selected(p, archives)).count()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn market_guides_check_outbound_links_even_when_the_entry_links_resolve() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let guides = ["plugins/README.md", "plugins/README.zh-CN.md"];
        let mut files = BTreeSet::from(["README.md".to_owned()]);
        fs::create_dir(root.join("plugins")).unwrap();
        fs::write(
            root.join("README.md"),
            "[English](plugins/README.md)\n[中文](plugins/README.zh-CN.md)",
        )
        .unwrap();
        let valid = "# Market\n[Home](../README.md)";
        for guide in guides {
            fs::write(root.join(guide), valid).unwrap();
            files.insert(guide.to_owned());
        }
        for guide in guides {
            fs::write(root.join(guide), "# Market\n[Home](../missing.md)").unwrap();
            validate(root, &BTreeSet::from(["README.md".to_owned()]), false, None).unwrap();
            assert_eq!(
                validate(root, &files, false, None).unwrap_err().to_string(),
                format!("{guide}:2: missing target: ../missing.md")
            );
            fs::write(root.join(guide), valid).unwrap();
            validate(root, &files, false, None).unwrap();
        }
    }

    #[test]
    fn archive_delta_compares_references_and_inbound_targets_to_a_git_tree() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(root)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        git(&["init", "--quiet"]);
        fs::create_dir_all(root.join("docs/archive")).unwrap();
        for entry in ENTRY {
            let file = root.join(entry);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        let old = root.join("docs/archive/a.md");
        let existing = "[old](gone) [target](b.md#heading)";
        fs::write(&old, existing).unwrap();
        let target = root.join("docs/archive/b.md");
        fs::write(&target, "# Heading").unwrap();
        fs::write(root.join("README.md"), "[a](docs/archive/a.md)").unwrap();
        let commit = |message: &str| {
            git(&["add", "-A"]);
            git(&[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "-m",
                message,
            ]);
        };
        commit("baseline");
        fs::write(&old, format!("edited\n{existing}")).unwrap();
        run(root, true).unwrap();
        assert!(
            check(root, true, None)
                .unwrap_err()
                .to_string()
                .contains("gone")
        );
        fs::write(&old, format!("{existing}\n[duplicate](gone)")).unwrap();
        assert_eq!(
            run(root, true).unwrap_err().to_string(),
            "docs/archive/a.md:2: missing target: gone"
        );
        fs::write(
            &old,
            format!("{existing}\n[details][source]\n[source]: missing.md"),
        )
        .unwrap();
        assert!(
            run(root, true)
                .unwrap_err()
                .to_string()
                .contains("missing.md")
        );
        fs::write(&old, existing).unwrap();
        fs::remove_file(&target).unwrap();
        assert_eq!(
            run(root, true).unwrap_err().to_string(),
            "docs/archive/a.md:1: missing target: b.md#heading"
        );
        fs::write(&target, "# Renamed").unwrap();
        assert!(
            run(root, true)
                .unwrap_err()
                .to_string()
                .contains("missing fragment")
        );
        fs::write(&target, "# Heading").unwrap();
        fs::rename(&target, root.join("docs/archive/moved.md")).unwrap();
        assert!(run(root, true).unwrap_err().to_string().contains("b.md"));
        commit("move target");
        fs::write(root.join("README.md"), "See [a](docs/archive/a.md)").unwrap();
        commit("unrelated edit");
        // HEAD and its parent already contain the move. The push base does not.
        run(root, true).unwrap();
        check(root, true, Some("HEAD^")).unwrap();
        assert_eq!(
            check(root, true, Some("HEAD~2")).unwrap_err().to_string(),
            "docs/archive/a.md:1: missing target: b.md#heading"
        );
        fs::write(&old, "[target](moved.md#heading)").unwrap();
        run(root, true).unwrap();
        fs::rename(&old, root.join("docs/archive/new.md")).unwrap();
        assert!(
            run(root, false)
                .unwrap_err()
                .to_string()
                .contains("docs/archive/a.md")
        );
    }

    #[test]
    fn links_headings_and_fenced_examples() {
        let g = Syntax::new();
        let text = "# 中文 标题\n# Repeated\n# Repeated\n<a id=\"manual\"></a>\n~~~md\n# Hidden\n[bad](ignored)\n~~~\nUse `<!--`, <!-- [bad](comment) --> ``[bad](code)``.\n[real](<image%20file> \"title\")\n<img srcset='one.png 1x, two.png 2x'>\n";
        let parsed = markup(text);
        let anchors = g.anchors(&parsed.anchors);
        for a in ["中文-标题", "repeated-1", "manual"] {
            assert!(anchors.contains(a));
        }
        assert!(!anchors.contains("hidden"));
        assert_eq!(
            g.links(&parsed.links)
                .iter()
                .map(|(_, s)| *s)
                .collect::<Vec<_>>(),
            ["image%20file", "one.png", "two.png"]
        );
        assert_eq!(decoded("a%20b").unwrap(), "a b");
        assert!(decoded("%fg").is_err());
    }
    #[test]
    fn settings_install_command_can_find_the_published_skill() {
        let root = crate::repository_root();
        let guide = fs::read_to_string(root.join("skills/patina-cli/SKILL.md")).unwrap();
        let mut lines = guide.lines();
        assert_eq!(lines.next(), Some("---"));
        let mut header = Vec::new();
        for line in lines.by_ref() {
            if line == "---" {
                assert!(header.contains(&"name: patina-cli"));
                assert!(header.iter().any(|s: &&str| {
                    s.strip_prefix("description:")
                        .is_some_and(|text| !text.trim().is_empty())
                }));
                return;
            }
            header.push(line);
        }
        panic!("Unclosed skill header");
    }

    #[test]
    fn installed_cli_skill_can_reach_both_guides_without_a_checkout() {
        let source = crate::repository_root().join("skills/patina-cli");
        let dir = tempfile::tempdir().unwrap();
        let installed = ".agents/skills/patina-cli";
        let mut docs = BTreeSet::new();
        for resource in [
            "SKILL.md",
            "references/reports.md",
            "references/classification.md",
        ] {
            let file = format!("{installed}/{resource}");
            let target = dir.path().join(&file);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(source.join(resource), target).unwrap();
            docs.insert(file);
        }
        validate(dir.path(), &docs, false, None).unwrap();

        let syntax = Syntax::new();
        for (from, to) in [
            ("SKILL.md", "references/reports.md"),
            ("SKILL.md", "references/classification.md"),
        ] {
            let text = fs::read_to_string(dir.path().join(installed).join(from)).unwrap();
            assert!(
                syntax
                    .links(&markup(&text).links)
                    .iter()
                    .any(|(_, link)| link.split('#').next() == Some(to)),
                "Missing installed skill route from {from} to {to}"
            );
        }
    }

    #[test]
    fn project_and_distributed_skill_markdown_are_current_documents() {
        for file in [
            ".agents/skills/patina-cli/SKILL.md",
            ".agents/skills/patina-cli/references/reports.md",
            ".agents/skills/example/templates/plan.md",
            "skills/patina-cli/SKILL.md",
            "skills/patina-cli/references/reports.md",
            "skills/patina-cli/references/classification.md",
        ] {
            assert!(selected(file, false) && !selected(file, true), "{file}");
        }
        for file in [
            ".agents/skills/example/evals/evals.json",
            ".agents/skills-copy/example/SKILL.md",
            "skills/other/SKILL.md",
            "skills/patina-cli-copy/references/reports.md",
            "skills/patina-cli/notes.md",
            "skills/patina-cli/references/reports.json",
        ] {
            assert!(!selected(file, false) && !selected(file, true), "{file}");
        }
    }

    #[test]
    fn project_skills_are_visible_to_git_and_checked_without_local_installer_state() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(
            Command::new("git")
                .current_dir(root)
                .args(["init", "-q"])
                .status()
                .unwrap()
                .success()
        );
        fs::write(root.join(".gitignore"), include_str!("../../../.gitignore")).unwrap();
        for entry in ENTRY {
            let path = root.join(entry);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let guide = ".agents/skills/example/SKILL.md";
        fs::create_dir_all(root.join(".agents/skills/example")).unwrap();
        fs::write(root.join("skills-lock.json"), "{}").unwrap();
        fs::create_dir_all(root.join("nested/.agents")).unwrap();
        fs::write(root.join("nested/.agents/notes.md"), "").unwrap();
        fs::write(root.join("README.md"), format!("[Skill]({guide})")).unwrap();
        fs::write(root.join(guide), "[Project](../../../AGENTS.md)").unwrap();
        check(root, false, None).unwrap();
        fs::write(root.join(guide), "[Guide](missing.md)").unwrap();
        let error = check(root, false, None).unwrap_err().to_string();
        assert!(
            error.contains(&format!("{guide}:1: missing target")),
            "{error}"
        );
    }

    #[test]
    fn cli_skill_links_report_broken_guide_and_reference_targets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let guide = "skills/patina-cli/SKILL.md";
        let reports = "skills/patina-cli/references/reports.md";
        let classification = "skills/patina-cli/references/classification.md";
        let files = BTreeSet::from([guide, reports, classification].map(str::to_owned));
        fs::create_dir_all(root.join("skills/patina-cli/references")).unwrap();
        fs::write(root.join(classification), "# Classification").unwrap();
        let check = |report: &str, anchor: &str| {
            fs::write(
                root.join(guide),
                format!("# Patina CLI\n[Reports](references/{report})\n[Classification](references/classification.md)"),
            )
            .unwrap();
            fs::write(
                root.join(reports),
                format!("# Usage analysis\n\n[Classification](classification.md#{anchor})"),
            )
            .unwrap();
            validate(root, &files, false, None)
        };
        check("reports.md", "classification").unwrap();
        let errors = check("missing.md", "gone").unwrap_err().to_string();
        for diagnostic in [
            format!("{guide}:2: missing target: references/missing.md"),
            format!("{reports}:3: missing fragment: classification.md#gone"),
        ] {
            assert!(errors.contains(&diagnostic), "{errors}");
        }
    }

    #[test]
    fn web_sync_documents_keep_archives_and_dependencies_separate() {
        for path in [
            "AGENTS.md",
            "README.md",
            "README.zh-CN.md",
            "CHANGELOG.md",
            "PRIVACY.md",
            "STORE_LISTING.md",
            "store-assets/README.md",
            "docs/development.md",
            "docs/release.md",
            "docs/reviewer-guide.md",
            "docs/store-releases/0.2.1.md",
        ] {
            let file = format!("extensions/web-sync/{path}");
            assert!(selected(&file, false), "{file}");
            assert!(!selected(&file, true) && !top_document(&file), "{file}");
        }
        for file in [
            "docs/archive/web-sync/history.md",
            "extensions/web-sync/docs/archive/old.md",
        ] {
            assert!(selected(file, true) && !selected(file, false), "{file}");
        }
        for file in [
            "extensions/web-sync/node_modules/example/README.md",
            "extensions/web-sync/dist/README.md",
            "extensions/web-sync-copy/README.md",
        ] {
            assert!(!selected(file, false), "{file}");
        }
    }

    #[test]
    fn web_sync_links_report_each_broken_target_at_its_source_line() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = "extensions/web-sync/README.md";
        let files = BTreeSet::from([file.to_owned()]);
        fs::create_dir_all(root.join("extensions/web-sync/store-assets")).unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(root.join("docs/web-sync-protocol.md"), "# Pairing").unwrap();
        fs::write(root.join("extensions/web-sync/store-assets/a.png"), []).unwrap();
        let source = "# Web Sync\n[protocol](../../docs/web-sync-protocol.md#pairing)\n[desktop](../../docs/)\n![preview](store-assets/a.png)\n<img srcset='store-assets/a.png 1x,\n store-assets/a.png 2x'>";
        let check = |text: &str| {
            fs::write(root.join(file), text).unwrap();
            validate(root, &files, false, None)
        };
        check(source).unwrap();
        for (old, new, diagnostic) in [
            ("#pairing", "#gone", "2: missing fragment"),
            ("../../docs/)", "../../gone/)", "3: missing target"),
            ("a.png)", "gone.png)", "4: missing target"),
            ("a.png 2x", "gone.png 2x", "6: missing target"),
        ] {
            let err = check(&source.replace(old, new)).unwrap_err().to_string();
            assert!(err.contains(&format!("{file}:{diagnostic}")), "{err}");
        }
        check(source).unwrap();
    }

    #[test]
    fn release_policy_keeps_the_version_in_the_workspace_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = "docs/release.md";
        let files = BTreeSet::from([path.to_owned()]);
        fs::create_dir(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join(path), "Current code version is 5.4.3").unwrap();
        assert!(validate(dir.path(), &files, false, None).is_err());
        fs::write(
            dir.path().join(path),
            "Use the workspace manifest for the version.",
        )
        .unwrap();
        validate(dir.path(), &files, false, None).unwrap();
    }

    #[test]
    fn local_paths_and_private_workspace_state_cannot_become_dependencies() {
        for path in [
            "extensions/web-sync/.agents/skills/example/SKILL.md",
            "nested\\.agents\\settings.json",
            ".agents/skills/example/.secrets/config",
            "nested\\SKILLS-lock.json",
            ".secrets/config",
            "examples/remote-status-bridge-worker/.dev.vars",
            "extensions/web-sync/.env.production",
            "extensions/web-sync/node_modules/package/info.md",
            "extensions/web-sync/dist/chromium/background.js",
            "extensions/web-sync/dist-release/addon.zip",
            "extensions/web-sync/web-ext-artifacts/addon.zip",
            "extensions/web-sync/.web-extension-id",
        ] {
            assert!(workspace_only(path), "{path}");
        }
        for path in [
            ".agents/skills/example/SKILL.md",
            ".agents/skills/example/evals/evals.json",
            "skills/patina-cli/SKILL.md",
            "examples/dist/index.html",
            "examples/remote-status-bridge-worker/.dev.vars.example",
            "extensions/web-sync/distribution/README.md",
            "docs/.agents-guide.md",
        ] {
            assert!(!workspace_only(path), "{path}");
        }
        let dir = tempfile::tempdir().unwrap();
        let files = BTreeSet::from(["README.md".to_owned()]);
        fs::create_dir_all(dir.path().join("extensions/web-sync/dist")).unwrap();
        fs::write(dir.path().join("extensions/web-sync/dist/bundle.js"), "").unwrap();
        for link in [
            "./extensions/web-sync/dist/bundle.js",
            "file:///tmp/guide",
            "C:/example/guide",
            r"D:\example\guide",
            "/etc/example",
            "%2Fetc%2Fexample",
            r"\\server\example",
            "extensions/web-sync/.agents%2Fskills/demo/SKILL.md",
            "skills-lock.json",
        ] {
            fs::write(dir.path().join("README.md"), format!("[link]({link})")).unwrap();
            let err = validate(dir.path(), &files, false, None).unwrap_err();
            assert!(err.to_string().contains("repository-relative"), "{err}");
        }
        fs::write(
            dir.path().join("README.md"),
            "[here](./README.md) [site](https://example.org)",
        )
        .unwrap();
        validate(dir.path(), &files, false, None).unwrap();
    }

    #[test]
    fn validates_missing_outside_and_duplicate_anchors() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        fs::create_dir(&root).unwrap();
        fs::write(temp.path().join("outside"), "private").unwrap();
        fs::write(
            root.join("README.md"),
            "# Known\n[good](#known)\n[missing](missing)\n[out](../outside)\n[bad](#other)",
        )
        .unwrap();
        let result = validate(&root, &BTreeSet::from(["README.md".into()]), false, None)
            .unwrap_err()
            .to_string();
        for e in ["missing target", "outside repository", "missing fragment"] {
            assert!(result.contains(e), "{result}");
        }
        assert!(selected("docs/working/new.md", false));
        assert!(!selected("docs/archive/old.md", false));
    }
}
