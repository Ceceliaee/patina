use super::*;
use std::fs;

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
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("Weixin.exe");
    let browser = dir.path().join("Browser.exe");
    let launcher = dir.path().join("Launcher.exe");
    let document = dir.path().join("notes.txt");
    for target in [&installed, &browser, &launcher] {
        fs::copy(std::env::current_exe().unwrap(), target).unwrap();
    }
    fs::write(&document, "Notes").unwrap();
    let registered = [(
        local_path(&installed).unwrap(),
        BTreeSet::from(["微信".to_owned()]),
    )]
    .into();
    let mut candidates = NamesByPath::new();
    for (name, target, args) in [
        ("微信", &installed, "--scene=startmenu"),
        ("浏览器", &browser, ""),
        ("攻略", &browser, "https://example.org/guide"),
        ("笔记", &browser, "notes.txt"),
        ("星布谷地", &launcher, "--game=example"),
        ("文档", &document, ""),
    ] {
        let path = dir.path().join(format!("{name}.lnk"));
        link(&path, target, args);
        if let Some((exe, has_args)) = shortcut(&path) {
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
