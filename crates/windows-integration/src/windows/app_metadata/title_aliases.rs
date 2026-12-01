use super::ComApartmentGuard;
use crate::windows::{foreground, handles::OwnedHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Read;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::{GetBinaryTypeW, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink,
    KF_FLAG_DEFAULT,
};
use winreg::{enums::*, RegKey};

type NamesByPath = BTreeMap<String, BTreeSet<String>>;

#[cfg(test)]
mod tests;

fn is_local_drive_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

fn local_path(path: &Path) -> Option<String> {
    if !is_local_drive_path(path) {
        return None;
    }
    // Registry entries and shell links can use different short and long names for one file.
    let resolved = path.canonicalize().ok()?;
    is_local_drive_path(&resolved).then_some(resolved.to_str()?.to_lowercase())
}

fn registered_names() -> NamesByPath {
    let mut names = NamesByPath::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | view,
            ) else {
                continue;
            };
            for key in root.enum_keys().flatten() {
                let Ok(entry) = root.open_subkey(key) else {
                    continue;
                };
                if let (Ok(icon), Ok(name)) = (
                    entry.get_value::<String, _>("DisplayIcon"),
                    entry.get_value::<String, _>("DisplayName"),
                ) {
                    let path = icon
                        .rsplit_once(',')
                        .filter(|(_, i)| i.trim().parse::<i32>().is_ok())
                        .map_or(icon.as_str(), |(p, _)| p);
                    if let Some(path) = local_path(Path::new(path.trim().trim_matches('"'))) {
                        names.entry(path).or_default().insert(name);
                    }
                }
            }
        }
    }
    names
}

fn shortcut(path: &Path) -> Option<(String, bool)> {
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let file: IPersistFile = link.cast().ok()?;
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut target = [0u16; 2048];
    let mut arguments = [0u16; 2048];
    unsafe {
        file.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        link.GetArguments(&mut arguments).ok()?;
    }
    let end = target.iter().position(|v| *v == 0)?;
    let target = OsString::from_wide(&target[..end]);
    let target = local_path(Path::new(&target))?;
    unsafe { GetBinaryTypeW(&HSTRING::from(&target), &mut 0) }.ok()?;
    Some((target, arguments[0] != 0))
}

fn add_shortcut(
    candidates: &mut NamesByPath,
    registered: &NamesByPath,
    target: String,
    name: &str,
    has_args: bool,
) {
    let names = candidates.entry(target.clone()).or_default();
    // An argument can select a document, web app or game owned by a different product.
    if !has_args
        || registered
            .get(&target)
            .is_some_and(|set| set.iter().any(|n| n.eq_ignore_ascii_case(name)))
    {
        names.insert(name.to_owned());
    }
}

fn start_menu(candidates: &mut NamesByPath, registered: &NamesByPath) {
    let mut folders = Vec::new();
    for id in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        if let Ok(raw) = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) } {
            folders.push(PathBuf::from(OsString::from_wide(unsafe { raw.as_wide() })));
            unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        }
    }
    while let Some(folder) = folders.pop() {
        let Ok(entries) = folder.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                if let (Some(name), Some((target, args))) =
                    (path.file_stem().and_then(|n| n.to_str()), shortcut(&path))
                {
                    add_shortcut(candidates, registered, target, name, args);
                }
            }
        }
    }
}

fn executable_paths(candidates: &mut NamesByPath) {
    // MUI entries locate previously run executables. Their cached display text may be a filename.
    if let Ok(cache) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache")
    {
        for (key, _) in cache.enum_values().flatten() {
            if let Some((path, field)) = key.rsplit_once('.') {
                if field.eq_ignore_ascii_case("FriendlyAppName") {
                    if let Some(path) = local_path(Path::new(path)) {
                        candidates.entry(path).or_default();
                    }
                }
            }
        }
    }
    let Ok(handle) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return;
    };
    let Some(handle) = OwnedHandle::new(handle) else {
        return;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut next = unsafe { Process32FirstW(handle.raw(), &mut entry) };
    while next.is_ok() {
        if let Some((_, path)) = foreground::process_identity(entry.th32ProcessID) {
            if let Some(path) = local_path(Path::new(&path)) {
                candidates.entry(path).or_default();
            }
        }
        next = unsafe { Process32NextW(handle.raw(), &mut entry) };
    }
}

fn unity_product(exe: &Path) -> Option<String> {
    let mut data_dir = exe.file_stem()?.to_os_string();
    data_dir.push("_Data");
    let file = std::fs::File::open(exe.with_file_name(data_dir).join("app.info")).ok()?;
    let mut contents = String::new();
    file.take(4097).read_to_string(&mut contents).ok()?;
    if contents.len() > 4096 {
        return None;
    }
    let mut lines = contents.trim_start_matches('\u{feff}').lines();
    let company = lines.next()?.trim();
    let product = lines.next()?.trim();
    (!company.is_empty()
        && !product.is_empty()
        && product.len() <= 512
        && lines.all(|line| line.trim().is_empty()))
    .then(|| product.to_owned())
}

fn by_executable(candidates: NamesByPath) -> BTreeMap<String, Vec<String>> {
    let mut unique = BTreeMap::new();
    for (path, mut names) in candidates {
        let exe = Path::new(&path);
        if !exe.is_file() {
            continue;
        }
        let Some(file) = exe.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        names.extend(unity_product(exe));
        // Old sessions carry only the filename. Two installed copies cannot be distinguished.
        unique
            .entry(file.to_ascii_lowercase())
            .and_modify(|value| *value = None)
            .or_insert(Some(names));
    }
    unique
        .into_iter()
        .filter_map(|(exe, names)| {
            let names = names?;
            (!names.is_empty()).then(|| (exe, names.into_iter().collect()))
        })
        .collect()
}

pub(in crate::windows) fn load() -> Result<BTreeMap<String, Vec<String>>, String> {
    let _apartment = ComApartmentGuard::initialize().ok_or("shell apartment unavailable")?;
    let registered = registered_names();
    let mut candidates = registered
        .keys()
        .map(|path| (path.clone(), BTreeSet::new()))
        .collect();
    start_menu(&mut candidates, &registered);
    executable_paths(&mut candidates);
    Ok(by_executable(candidates))
}
