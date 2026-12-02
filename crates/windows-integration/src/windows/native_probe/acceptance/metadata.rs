use super::*;

/// Exercise both optional metadata lanes and one continuously needed lane
/// across a real minute of inactivity, then repeat the same requests.
pub fn verify_idle_metadata(executable: &std::path::Path) -> Result<(), String> {
    let kinds = [ProbeKind::Name, ProbeKind::Icon, ProbeKind::Foreground];
    let path =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("missing SystemRoot")?)
            .join("System32/cmd.exe")
            .to_string_lossy()
            .into_owned();
    let burst = || -> Result<_, String> {
        let mut samples = Vec::new();
        let mut metadata = Vec::new();
        for kind in kinds {
            let mut lane = lanes()[kind as usize].lock().unwrap();
            let started = Instant::now();
            let read = match kind {
                ProbeKind::Name => Some(RequestBody::Name {
                    process_path: path.clone(),
                    app_user_model_id: String::new(),
                }),
                ProbeKind::Icon => Some(RequestBody::Icon(IconRequest {
                    process_id: 0,
                    process_path: path.clone(),
                    exe_name: "cmd.exe".into(),
                    app_user_model_id: String::new(),
                    window_class: String::new(),
                    root_owner_hwnd: String::new(),
                    hwnd: String::new(),
                })),
                _ => None,
            };
            if let Some(body) = read {
                let value: Option<String> = lane.call(executable, kind, body, CALL_BUDGET)?;
                metadata.push(
                    value
                        .filter(|s| !s.trim().is_empty())
                        .ok_or("empty metadata result")?,
                );
            }
            for value in 0..12 {
                let echoed: u64 = lane.call(
                    executable,
                    kind,
                    RequestBody::Test(TestAction::Echo(value)),
                    CALL_BUDGET,
                )?;
                assert_eq!(echoed, value);
            }
            let micros = started.elapsed().as_micros() as u64;
            let resources: serde_json::Value = lane.call(
                executable,
                kind,
                RequestBody::Test(TestAction::ResourceSnapshot),
                CALL_BUDGET,
            )?;
            samples.push(serde_json::json!({
                "kind":kind.argument(), "pid":lane.process.as_ref().unwrap().id(),
                "burstMicros":micros, "resources":resources
            }));
        }
        Ok((samples, metadata))
    };
    let (first, original) = burst()?;
    let host_before = super::super::super::resource::current_process_resource_snapshot();
    std::thread::sleep(Duration::from_secs(63));
    let idle = diagnostics()
        .into_iter()
        .filter(|d| kinds.iter().any(|k| k.argument() == d.kind))
        .collect::<Vec<_>>();
    let host_idle = super::super::super::resource::current_process_resource_snapshot();
    let (next, resumed) = burst()?;
    assert_eq!(original, resumed);
    println!(
        "METADATA_IDLE {}",
        serde_json::json!({
            "first":first, "idle":idle, "next":next, "ownerBefore":host_before, "ownerIdle":host_idle
        })
    );
    for (i, kind) in kinds.iter().enumerate() {
        let observed = idle.iter().find(|d| d.kind == kind.argument()).unwrap();
        if *kind == ProbeKind::Foreground {
            assert_eq!(
                observed.process_id,
                first[i]["pid"].as_u64().unwrap() as u32
            );
            assert_eq!(first[i]["pid"], next[i]["pid"]);
        } else {
            assert_eq!(observed.process_id, 0);
            let exit = observed.last_exit.as_ref().unwrap();
            assert_eq!(Some(u64::from(exit.process_id)), first[i]["pid"].as_u64());
            assert_eq!(exit.code, 0);
            assert!(!exit.termination_requested);
            assert!(observed.caches.is_none());
        }
    }
    Ok(())
}
