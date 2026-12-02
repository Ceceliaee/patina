use super::*;
use std::fs;

#[test]
fn equivalent_local_paths_identify_the_same_existing_target() {
    let root = tempfile::tempdir().unwrap();
    for directory in ["Tools", "Local apps"] {
        let install = root.path().join(directory);
        fs::create_dir_all(install.join("support")).unwrap();
        for basename in ["Editor.exe", "Reader.Tools.exe"] {
            let binary = install.join(basename);
            fs::write(&binary, []).unwrap();
            let identity = local_path(&binary).unwrap();
            for parent in [&install, &install.join("support").join("..")] {
                for name in [basename.to_owned(), basename.to_ascii_uppercase()] {
                    let spelling = parent.join(name);
                    assert_eq!(
                        local_path(&spelling).as_ref(),
                        Some(&identity),
                        "{spelling:?}"
                    );
                }
            }
            fs::remove_file(&binary).unwrap();
            assert!(local_path(&binary).is_none());
        }
    }
}

fn link(path: &Path, target: &Path, args: &str) {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(&HSTRING::from(target.as_os_str())).unwrap();
        link.SetArguments(&HSTRING::from(args)).unwrap();
        let file: IPersistFile = link.cast().unwrap();
        file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
    }
}

#[test]
fn shortcuts_bind_local_names_to_the_executable_they_launch() {
    let _com = ComApartmentGuard::initialize().unwrap();
    let dir = tempfile::tempdir_in(std::env::var_os("TEMP").unwrap()).unwrap();
    let installed = dir.path().join("Weixin.exe");
    let browser = dir.path().join("Browser.exe");
    let launcher = dir.path().join("Launcher.exe");
    let document = dir.path().join("notes.txt");
    for target in [&installed, &browser, &launcher] {
        fs::copy(std::env::current_exe().unwrap(), target).unwrap();
    }
    fs::write(&document, "Notes").unwrap();
    let browser_link_target = Path::new("%TEMP%")
        .join(dir.path().file_name().unwrap())
        .join("Browser.exe");
    let registered = [(
        local_path(&installed).unwrap(),
        BTreeSet::from(["微信".to_owned()]),
    )]
    .into();
    let mut candidates = NamesByPath::new();
    for (name, target, args) in [
        ("微信", &installed, "--scene=startmenu"),
        ("浏览器", &browser_link_target, ""),
        ("攻略", &browser, "https://example.org/guide"),
        ("笔记", &browser, "notes.txt"),
        ("星布谷地", &launcher, "--game=example"),
        ("文档", &document, ""),
    ] {
        let path = dir.path().join(format!("{name}.lnk"));
        link(&path, target, args);
        if target == &document {
            assert!(shortcut(&path).is_none());
        } else {
            let (exe, has_args) = shortcut(&path).expect("shortcut must identify its executable");
            add_shortcut(&mut candidates, &registered, exe, name, has_args);
        }
    }
    let result = by_executable(candidates);
    assert_eq!(result["weixin.exe"], ["微信"]);
    assert_eq!(result["browser.exe"], ["浏览器"]);
    assert_eq!(result.len(), 2);
}

#[test]
fn unity_product_belongs_to_the_matching_binary_only() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("PetitPlanet.exe");
    fs::write(&exe, []).unwrap();
    let data = dir.path().join("PetitPlanet_Data");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("app.info"), "\u{feff}Studio\r\n星布谷地\r\n").unwrap();
    let mut paths = NamesByPath::new();
    paths.entry(local_path(&exe).unwrap()).or_default();
    assert_eq!(
        by_executable(paths.clone())["petitplanet.exe"],
        ["星布谷地"]
    );
    assert!(unity_product(&dir.path().join("Launcher.exe")).is_none());
    let other = dir.path().join("another");
    fs::create_dir(&other).unwrap();
    let duplicate = other.join("PetitPlanet.exe");
    fs::write(&duplicate, []).unwrap();
    paths.entry(local_path(&duplicate).unwrap()).or_default();
    assert!(by_executable(paths).is_empty());
    fs::write(data.join("app.info"), "Studio\n").unwrap();
    assert!(unity_product(&exe).is_none());
}
