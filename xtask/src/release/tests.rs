use super::*;
use crate::release::assets::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use patina_updater::{Artifact, Config, Manifest};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn pe_bytes(t: Target) -> Vec<u8> {
    let mut bytes = vec![0; 128];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
    bytes[64..68].copy_from_slice(b"PE\0\0");
    bytes[68..70].copy_from_slice(
        &(match t {
            Target::X64 => 0x8664u16,
            Target::Arm64 => 0xaa64u16,
        })
        .to_le_bytes(),
    );
    bytes
}
#[test]
fn signed_bundles_require_both_programs_for_each_architecture() -> Result<()> {
    // v1.10.0 verifies both installers against the public key embedded in its executable.
    let bundled_key = String::from_utf8(STANDARD.decode(Config::bundled().public_key)?)?;
    assert_eq!(
        bundled_key.lines().nth(1),
        Some("RWS8Vnk9uTaDSDCjB6PAuIIr4lCVvUE9uLAT+Dfz/qeYXGtwJzkEsBYZ")
    );
    let fixture: Manifest = serde_json::from_str(include_str!(
        "../../../crates/updater/tests/fixtures/feed/manifest.json"
    ))?;
    let ver = version("0.2.0")?;
    let root = tempfile::tempdir()?;
    let input = root.path().join("input");
    let output = root.path().join("dist");
    let config: Config = serde_json::from_str(include_str!(
        "../../../crates/updater/tests/fixtures/feed/config.json"
    ))?;
    let payload = include_bytes!("../../../crates/updater/tests/fixtures/feed/payload.bin");
    for t in TARGETS {
        let dir = input.join(arch(t));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(installer_name(&ver, t)), payload)?;
        fs::write(dir.join(EXECUTABLE), pe_bytes(t))?;
        fs::write(dir.join(CLI), pe_bytes(t))?;
        fs::write(dir.join(PROGRAM_HASHES), program_hashes(&dir)?)?;
        let entry = Artifact {
            url: asset_url(&ver, "example/patina", t)?,
            size: payload.len() as u64,
            signature: fixture.platforms[t.key()].signature.clone(),
        };
        write_manifest(
            &dir.join(MANIFEST),
            &Manifest {
                schema: 1,
                application: config.application.clone(),
                platforms: BTreeMap::from([(t.key().to_owned(), entry)]),
                version: ver.to_string(),
                notes: String::new(),
            },
        )?;
    }
    let original = read_build_installers(&input, &ver, "example/patina", &config)?;
    prepare(&output, &ver, "notes", &config, &original)?;
    let check = || {
        verify_assets(
            &output,
            &ver,
            "notes",
            &config,
            &read_build_installers(&input, &ver, "example/patina", &config)?,
        )
    };
    check()?;
    assert!(prepare(&output, &ver, "notes", &config, &original).is_err());
    check()?;
    let manifest = read_manifest(&output.join(MANIFEST))?;
    let published_bytes = fs::read(output.join(MANIFEST))?;
    fs::write(output.join(MANIFEST), b"{}")?;
    assert!(check().is_err());
    fs::write(output.join(MANIFEST), &published_bytes)?;
    let mirrored = mirror(
        manifest.clone(),
        "example/patina",
        "https://mirror.example/patina",
    )?;
    assert!(
        mirrored.platforms["windows-x86_64"]
            .url
            .ends_with("/patina/desktop/releases/v0.2.0/Patina_0.2.0_x64-setup.exe")
    );
    for failure in [None, Some(1), Some(2), Some(3)] {
        let mut published = Vec::new();
        let result =
            delivery::publish_mirror_files(&output, &mirrored, &config, |path, key, root| {
                assert!(path.is_file());
                published.push(key.to_owned());
                if Some(published.len()) == failure {
                    return Err("simulated object readback failure".into());
                }
                if root {
                    assert_eq!(key, MANIFEST);
                    assert_eq!(read_manifest(path)?, mirrored);
                }
                Ok(())
            });
        assert_eq!(result.is_err(), failure.is_some());
        assert_eq!(published.len(), failure.unwrap_or(3));
        assert_eq!(
            published.contains(&MANIFEST.to_owned()),
            failure.is_none_or(|n| n >= 3)
        );
    }
    advance(&mirrored, &mirrored)?;
    let current_path = root.path().join(MANIFEST);
    fs::write(
        &current_path,
        include_bytes!("../../../crates/updater/tests/fixtures/tauri-1.10.0.json"),
    )?;
    for (version, allowed) in [("1.9.0", false), ("1.10.0", false), ("1.11.0", true)] {
        let mut next = mirrored.clone();
        next.version = version.into();
        assert_eq!(advance_from_file(&next, &current_path).is_ok(), allowed);
    }
    let mut newer = mirrored.clone();
    newer.version = "0.10.0".into();
    assert!(advance(&mirrored, &newer).is_err());
    advance(&newer, &mirrored)?;
    newer.version = "0.2.0".into();
    newer.notes = "different".into();
    assert!(advance(&mirrored, &newer).is_err());
    for bad in [
        "http://mirror.example",
        "https://user@mirror.example",
        "https://mirror.example/?x=1",
        "https://mirror.example/#frag",
    ] {
        assert!(mirror(manifest.clone(), "example/patina", bad).is_err());
    }
    for which in 0..7 {
        let mut changed = manifest.clone();
        match which {
            0 => {
                changed.platforms.remove("windows-x86_64");
            }
            1 => changed.application = "other".into(),
            2 => changed.version = "2.0.0".into(),
            3 => changed.notes.clear(),
            4 => changed.platforms.get_mut("windows-x86_64").unwrap().size += 1,
            5 => {
                changed
                    .platforms
                    .get_mut("windows-x86_64")
                    .unwrap()
                    .signature = fixture.platforms[Target::Arm64.key()].signature.clone()
            }
            _ => {
                changed.platforms.get_mut("windows-x86_64").unwrap().url =
                    "https://example.com/invalid".into()
            }
        }
        fs::write(output.join(MANIFEST), serde_json::to_vec(&changed)?)?;
        assert!(check().is_err());
    }
    fs::write(output.join(MANIFEST), &published_bytes)?;
    let sum = output.join("SHA256SUMS.txt");
    let valid = fs::read_to_string(&sum)?;
    for bad in [
        valid.replace('\n', "\r\n"),
        format!("\u{feff}{valid}"),
        valid.replace("  ", " "),
        format!("{valid}{valid}"),
        valid.trim_end().to_owned(),
    ] {
        fs::write(&sum, bad)?;
        assert!(check().is_err());
    }
    fs::write(sum, valid)?;
    fs::write(output.join("unintended.txt"), "example")?;
    assert!(check().is_err());
    fs::remove_file(output.join("unintended.txt"))?;
    let installer = output.join(installer_name(&ver, Target::X64));
    let mut bytes = payload.to_vec();
    bytes[0] ^= 1;
    fs::write(&installer, bytes)?;
    assert!(check().is_err());
    fs::write(installer, payload)?;
    let file = input.join("arm64").join(EXECUTABLE);
    fs::remove_file(&file)?;
    assert!(check().is_err());
    fs::write(&file, pe_bytes(Target::X64))?;
    assert!(check().is_err());
    fs::write(file, pe_bytes(Target::Arm64))?;
    let cli = input.join("arm64").join(CLI);
    fs::remove_file(&cli)?;
    assert!(check().is_err());
    fs::write(&cli, pe_bytes(Target::X64))?;
    assert!(check().is_err());
    let mut replaced = pe_bytes(Target::Arm64);
    replaced.push(1);
    fs::write(&cli, replaced)?;
    assert!(check().is_err());
    fs::write(&cli, pe_bytes(Target::Arm64))?;
    let obsolete = input.join("arm64").join("patina-ui.exe");
    fs::write(&obsolete, pe_bytes(Target::Arm64))?;
    assert!(check().is_err());
    fs::remove_file(obsolete)?;
    check()?;
    Ok(())
}
#[test]
fn release_gate_requires_finished_bilingual_notes_without_breaking_old_readers() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let file = root.join("CHANGELOG.md");
    let old = "## [1.0.0] - 2026-01-01\nRelease: 中文\nApp note: 中文\n### Fixed\n- 修复\n";
    let entry = "## [2.0.0] - 2026-02-01\nRelease: 中文\nApp note: 中文\nApp note en: English\n### Added\n- 新增\n";
    fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = '2.0.0'\n",
    )?;
    let write = |section: &str| {
        fs::write(
            &file,
            format!("## [Unreleased]\nRelease: 待定。\n{section}{old}"),
        )
    };
    write(entry)?;
    check_current_notes(root)?;
    write(&entry.replace("2026-02-01", "2024-02-29"))?;
    check_current_notes(root)?;
    assert_eq!(changelog::read(root, &version("1.0.0")?)?.app(), "中文");
    for bad in [
        entry.replace("2026-02-01", "2026-02-29"),
        entry.replace("2026-02-01", "2026-04-31"),
        entry.replace("2026-02-01", "2026-2-01"),
        entry.replace("2026-02-01", "+026-02-01"),
        entry.replace("App note en: English\n", ""),
        entry.replace("English", " "),
        entry.replace("English", "TBD."),
        entry.replace("中文", "待定。"),
        entry.replace("English", "English\nApp note en: Other"),
        entry.repeat(2),
    ] {
        write(&bad)?;
        assert!(check_current_notes(root).is_err(), "{bad}");
        assert!(run(root, &["validate-changelog".into(), "2.0.0".into()]).is_err());
        assert!(
            run(
                root,
                &[
                    "write-release-notes".into(),
                    "2.0.0".into(),
                    "result.md".into()
                ]
            )
            .is_err()
        );
        assert!(!root.join("result.md").exists());
    }
    Ok(())
}

#[test]
fn release_notes_validate_limits_and_visible_sections() -> Result<()> {
    let v = version("2.0.0")?;
    let source = "## [2.0.0] - 2026-01-01\nRelease: Stable\nApp note: 中文\nApp note en: English\n### Changed\n- First\n### Internal\n- Hidden\n### Removed\n- Old\n";
    let notes = changelog::parse(source, &v)?;
    assert_eq!(notes.app(), "zh-CN: 中文\nen-US: English");
    let public = notes.public(&v)?;
    assert!(public.starts_with("**Stable**\n\n### 改变\n\n- First\n\n### 去除\n\n- Old\n"));
    for x in ["x64-setup.exe", "arm64-setup.exe"] {
        assert!(public.contains(x));
    }
    assert!(!public.contains("Hidden"));
    assert_eq!(
        changelog::parse(&source.replace("App note en: English\n", ""), &v)?.app(),
        "中文"
    );
    for x in ["Release: Stable", "App note: 中文"] {
        assert!(changelog::parse(&source.replace(x, ""), &v).is_err());
    }
    assert!(changelog::parse(&source.replace("Release: Stable", "Release: TODO"), &v).is_err());
    let too_many = format!("{source}{}", "- More\n".repeat(6));
    assert!(changelog::parse(&too_many, &v).is_err());
    let minor = version("1.10.0-rc.1")?;
    assert!(changelog::parse(&too_many.replace("2.0.0", &minor.to_string()), &minor).is_ok());
    for invalid in ["2.0", "v2.0.0", "1.2.3+build", "../0.2.3", "0.1.2-01"] {
        assert!(version(invalid).is_err());
    }
    Ok(())
}

#[test]
fn verification_binds_exact_repo_revision_attempt_and_jobs() -> Result<()> {
    let sha = "ab".repeat(20);
    let repo = "example/patina";
    let tag = "refs/tags/v1.10.0";
    let object = "ef".repeat(20);
    let advertised = format!("{object}\t{tag}\n{sha}\t{tag}^{{}}\n");
    assert_eq!(delivery::tag_commit(&advertised, tag, &object)?, sha);
    assert_eq!(delivery::tag_commit(&advertised, tag, &sha)?, sha);
    assert!(delivery::tag_commit(&advertised, tag, &"00".repeat(20)).is_err());
    assert_eq!(
        delivery::tag_commit(&format!("{sha}\t{tag}\n"), tag, &sha)?,
        sha
    );
    let run = json!({"id":7,"run_attempt":2,"path":".github/workflows/verify.yml","event":"push","head_branch":"main","head_sha":sha,"repository":{"full_name":repo},"head_repository":{"full_name":repo},"status":"completed","conclusion":"success"});
    let names = [
        "Verify commit",
        "Repo checks",
        "Headless checks (x64)",
        "Headless checks (arm64)",
        "Windows E2E (x64)",
        "Windows E2E (arm64)",
    ];
    let jobs=names.map(|name|json!({"name":name,"run_id":7,"head_sha":sha,"status":"completed","conclusion":"success"}));
    let inspect = |run: Value, jobs: Value, count: usize| {
        gate::verified(repo, &sha, |url| {
            if url.ends_with("/7/attempts/2/jobs?per_page=100") {
                Ok(json!({"jobs":jobs,"total_count":count}))
            } else if url.ends_with(&format!("branch=main&event=push&head_sha={sha}&per_page=1")) {
                Ok(json!({"workflow_runs":[run]}))
            } else {
                Err("Unexpected API route".into())
            }
        })
    };
    assert!(inspect(run.clone(), json!(jobs), 6)?.ends_with("/7/attempts/2"));
    for outcome in ["failure", "skipped"] {
        let mut bad = json!(jobs);
        bad[1]["conclusion"] = json!(outcome);
        assert!(inspect(run.clone(), bad, 6).is_err());
    }
    for field in [
        "head_sha",
        "status",
        "conclusion",
        "event",
        "head_branch",
        "path",
    ] {
        let mut bad = run.clone();
        bad[field] = json!("different");
        assert!(inspect(bad, json!(jobs), 6).is_err());
    }
    for field in ["repository", "head_repository"] {
        let mut bad = run.clone();
        bad[field]["full_name"] = json!("elsewhere/patina");
        assert!(inspect(bad, json!(jobs), 6).is_err());
    }
    for field in ["run_id", "head_sha", "status", "conclusion", "name"] {
        let mut bad = json!(jobs);
        bad[0][field] = json!("wrong");
        assert!(inspect(run.clone(), bad, 6).is_err());
    }
    assert!(inspect(run, json!(jobs), 7).is_err());
    Ok(())
}

#[test]
fn desktop_release_reads_only_its_own_version_and_notes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let web = root.path().join("extensions/web-sync");
    fs::create_dir_all(&web)?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[workspace.package]\nversion = '3.1.0'\n",
    )?;
    fs::write(
        root.path().join("CHANGELOG.md"),
        "## [3.1.0] - 2026-01-01\nRelease: Desktop\nApp note: 桌面\n### Added\n- Desktop change\n",
    )?;
    fs::write(web.join("package.json"), r#"{"version":"0.4.1"}"#)?;
    fs::write(
        web.join("CHANGELOG.md"),
        "## [0.4.1] - 2026-01-01\nRelease: Browser\n### Added\n- Browser change\n",
    )?;
    let desktop = version::current(root.path())?;
    assert_eq!(desktop, version("3.1.0")?);
    let notes = changelog::read(root.path(), &desktop)?;
    assert_eq!(notes.app(), "桌面");
    assert!(notes.public(&desktop)?.starts_with("**Desktop**"));
    assert!(changelog::read(root.path(), &version("0.4.1")?).is_err());
    Ok(())
}

#[test]
fn application_and_version_bound_crates_follow_the_product_version() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[workspace]\nmembers=['apps/*','crates/*']\nresolver='3'\n[workspace.package]\nversion = '1.0.0'\n",
    )?;
    let app = root.path().join("apps/patina");
    fs::create_dir_all(app.join("src"))?;
    fs::write(app.join("src/main.rs"), "fn main() {}")?;
    fs::write(
        app.join("Cargo.toml"),
        "[package]\nname='patina'\nversion.workspace=true\n",
    )?;
    let mut lock = String::from("[[package]]\nname='patina'\nversion='1.0.0'\n");
    let shared = root.path().join("crates/desktop-protocol");
    fs::create_dir_all(shared.join("src"))?;
    fs::write(shared.join("src/lib.rs"), "")?;
    fs::write(
        shared.join("Cargo.toml"),
        "[package]\nname='protocol'\nversion.workspace=true\n",
    )?;
    lock.push_str("[[package]]\nname='protocol'\nversion='1.0.0'\n");
    lock.push_str("[[package]]\nname='sdk'\nversion='9.8.7'\n");
    fs::write(root.path().join("Cargo.lock"), lock)?;
    let old = version("1.0.0")?;
    let next = version("1.1.0-beta.1")?;
    version::validate(root.path(), &old)?;
    assert!(version::validate(root.path(), &next).is_err());
    version::sync(root.path(), &next)?;
    version::validate(root.path(), &next)?;
    assert!(fs::read_to_string(root.path().join("Cargo.lock"))?.contains("version='9.8.7'"));
    Ok(())
}
