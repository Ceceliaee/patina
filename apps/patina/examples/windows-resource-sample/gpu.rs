use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use windows::{
    Win32::System::Performance::*,
    core::{Owned, PCWSTR, w},
};

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Usage {
    dedicated_bytes: Option<u64>,
    shared_bytes: Option<u64>,
}

type Sample = HashMap<u32, BTreeMap<String, Usage>>;

pub(super) struct GpuMemory {
    query: Owned<PDH_HQUERY>,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

fn check(status: u32) -> Result<(), String> {
    match status {
        0 => Ok(()),
        code => Err(format!("GPU Process Memory counter failed: 0x{code:08x}")),
    }
}

impl GpuMemory {
    pub(super) fn open() -> Result<Self, String> {
        let mut query = PDH_HQUERY::default();
        check(unsafe { PdhOpenQueryW(None, 0, &mut query) })?;
        let query = unsafe { Owned::new(query) };
        let counter = |path: PCWSTR| {
            let mut handle = PDH_HCOUNTER::default();
            check(unsafe { PdhAddEnglishCounterW(*query, path, 0, &mut handle) })?;
            Ok::<_, String>(handle)
        };
        Ok(Self {
            dedicated: counter(w!(r"\GPU Process Memory(*)\Dedicated Usage"))?,
            shared: counter(w!(r"\GPU Process Memory(*)\Shared Usage"))?,
            query,
        })
    }

    pub(super) fn collect(&self) -> Result<Sample, String> {
        check(unsafe { PdhCollectQueryData(*self.query) })?;
        let mut sample = Sample::new();
        for (counter, dedicated) in [(self.dedicated, true), (self.shared, false)] {
            let (mut bytes, mut count) = (0, 0);
            let status = unsafe { PdhGetRawCounterArrayW(counter, &mut bytes, &mut count, None) };
            if status != PDH_MORE_DATA {
                check(status)?;
                continue;
            }
            // PDH writes both the aligned item array and its instance names into this buffer.
            let slots = (bytes as usize).div_ceil(size_of::<PDH_RAW_COUNTER_ITEM_W>());
            let mut buffer = vec![PDH_RAW_COUNTER_ITEM_W::default(); slots];
            check(unsafe {
                PdhGetRawCounterArrayW(counter, &mut bytes, &mut count, Some(buffer.as_mut_ptr()))
            })?;
            for item in &buffer[..count as usize] {
                let name = unsafe { item.szName.to_string() }.map_err(|error| error.to_string())?;
                let Some((pid, adapter)) =
                    name.strip_prefix("pid_").and_then(|n| n.split_once('_'))
                else {
                    continue;
                };
                let Ok(pid) = pid.parse::<u32>() else {
                    continue;
                };
                let usage = sample
                    .entry(pid)
                    .or_default()
                    .entry(adapter.into())
                    .or_default();
                let raw = item.RawValue;
                let bytes = match raw.CStatus {
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA => {
                        u64::try_from(raw.FirstValue).ok()
                    }
                    _ => None,
                };
                if dedicated {
                    usage.dedicated_bytes = bytes;
                } else {
                    usage.shared_bytes = bytes;
                }
            }
        }
        Ok(sample)
    }
}
