//! Spawn the GUI-subsystem probe with explicit Windows startup feedback.
use super::super::{fault, worker};
use super::ProbeKind;
use std::ffi::OsString;
use std::io::{self, PipeReader, PipeWriter};
use std::mem::{size_of, size_of_val};
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
};
use std::path::Path;
use windows::core::{Owned, HSTRING, PCWSTR, PWSTR};
use windows::Win32::{
    Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT},
    Globalization::{CompareStringOrdinal, CSTR_EQUAL},
    System::Threading::{
        CreateProcessW, InitializeProcThreadAttributeList, UpdateProcThreadAttribute,
        CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
        LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        STARTF_FORCEOFFFEEDBACK, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
    },
};

pub(super) struct Child {
    process: OwnedHandle,
    pid: u32,
    pub(super) stdin: Option<PipeWriter>,
    pub(super) stdout: Option<PipeReader>,
}

impl Child {
    pub(super) fn id(&self) -> u32 {
        self.pid
    }
}

impl AsRawHandle for Child {
    fn as_raw_handle(&self) -> RawHandle {
        self.process.as_raw_handle()
    }
}

// Nested shell probes must replace the parent's fault slot. Compare names using
// Windows' case-insensitive ordinal ordering and preserve UTF-16 values verbatim.
fn environment(vars: impl Iterator<Item = (OsString, OsString)>, fault_name: &str) -> Vec<u16> {
    let slot: Vec<_> = fault::ENVIRONMENT.encode_utf16().collect();
    let mut entries: Vec<_> = vars
        .map(|(key, value)| (key.encode_wide().collect::<Vec<_>>(), value))
        .filter(|(key, _)| unsafe { CompareStringOrdinal(key, &slot, true) != CSTR_EQUAL })
        .collect();
    entries.push((slot, fault_name.into()));
    entries.sort_unstable_by(|(a, _), (b, _)| unsafe {
        CompareStringOrdinal(a, b, true).0.cmp(&CSTR_EQUAL.0)
    });
    let mut block = Vec::new();
    for (key, value) in entries {
        block.extend(key);
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

pub(super) fn spawn(executable: &Path, kind: ProbeKind, fault_name: &str) -> io::Result<Child> {
    let image = HSTRING::from(executable.as_os_str());
    if image.contains(&0) || image.contains(&(b'"' as u16)) || fault_name.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Only the executable path varies. Both arguments come from the role protocol.
    let mut line = vec![b'"' as u16];
    line.extend_from_slice(&image);
    line.extend(format!("\" --role \"{}\" {}", worker::ROLE, kind.argument()).encode_utf16());
    line.push(0);
    let env = environment(std::env::vars_os(), fault_name);
    let (input, stdin) = io::pipe()?;
    let (stdout, output) = io::pipe()?;
    let error = std::fs::File::options().write(true).open("NUL")?;
    let handles = [
        HANDLE(input.as_raw_handle()),
        HANDLE(output.as_raw_handle()),
        HANDLE(error.as_raw_handle()),
    ];
    // The caller excludes ordinary Command spawns until these three child ends
    // drop. Concurrent probes inherit only the handles in their own list.
    let mut size = 0;
    unsafe {
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
    }
    if size == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut memory = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(memory.as_mut_ptr().cast());
    unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)? };
    // Drop the attribute list before its backing memory and handle array.
    let _list = unsafe { Owned::new(list) };
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            // The shared GUI executable would otherwise display the system's
            // background-working cursor even when this role never opens a window.
            dwFlags: STARTF_USESTDHANDLES | STARTF_FORCEOFFFEEDBACK,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        },
        lpAttributeList: list,
    };
    let mut process = PROCESS_INFORMATION::default();
    unsafe {
        for handle in handles {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handles.as_ptr().cast()),
            size_of_val(&handles),
            None,
            None,
        )?;
        CreateProcessW(
            &image,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            Some(env.as_ptr().cast()),
            PCWSTR::null(),
            &startup.StartupInfo,
            &mut process,
        )?;
        drop(Owned::new(process.hThread));
        Ok(Child {
            process: OwnedHandle::from_raw_handle(process.hProcess.0),
            pid: process.dwProcessId,
            stdin: Some(stdin),
            stdout: Some(stdout),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_environment_replaces_inherited_slot_and_preserves_unicode() {
        let vars = [
            ("z".into(), "λ=1".into()),
            (fault::ENVIRONMENT.to_lowercase().into(), "parent".into()),
            ("=C:".into(), r"C:\测试".into()),
        ];
        let block = environment(vars.into_iter(), "child");
        let expected = format!("=C:=C:\\测试\0{}=child\0z=λ=1\0\0", fault::ENVIRONMENT);
        assert_eq!(block, expected.encode_utf16().collect::<Vec<_>>());
    }
}
