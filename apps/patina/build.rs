use std::env;
#[path = "../../packaging/windows/executable.rs"]
mod executable;

fn main() {
    executable::main();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Unoptimized GPUI rendering can exhaust the default 1 MiB stack when
        // opening a nested calendar. Increase the reserve only for these builds.
        if env::var("OPT_LEVEL").as_deref() == Ok("0") {
            println!("cargo:rustc-link-arg-bin=patina=/STACK:4194304");
        }
        println!("cargo:rustc-link-arg-bin=patina=delayimp.lib");
        for dll in [
            "comctl32.dll",
            "crypt32.dll",
            "d3d11.dll",
            "d3dcompiler_47.dll",
            "dcomp.dll",
            "dwrite.dll",
            "dwmapi.dll",
            "dxgi.dll",
            "icuuc.dll",
            "imm32.dll",
            "uiautomationcore.dll",
            "userenv.dll",
            "version.dll",
            "winhttp.dll",
            "winmm.dll",
            "ws2_32.dll",
            "wtsapi32.dll",
        ] {
            println!("cargo:rustc-link-arg-bin=patina=/DELAYLOAD:{dll}");
        }
    }
}
