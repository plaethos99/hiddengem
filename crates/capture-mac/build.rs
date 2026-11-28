fn main() {
    println!("cargo:rerun-if-changed=swift/ScreenCaptureBridge.swift");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "macos" {
        return;
    }

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "arm64".into());
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    let target_triple = format!("{swift_arch}-apple-macos13.0");
    let lib_path = format!("{out_dir}/libhiddengem_mac_bridge.a");

    let status = std::process::Command::new("swiftc")
        .args([
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
            "-target",
            &target_triple,
            "swift/ScreenCaptureBridge.swift",
            "-o",
            &lib_path,
        ])
        .status()
        .expect("Failed to invoke swiftc");

    assert!(status.success(), "swiftc failed to compile ScreenCaptureBridge.swift");

    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=hiddengem_mac_bridge");

    // Link Apple system frameworks required by ScreenCaptureKit & Presenter UI
    for fw in [
        "Foundation",
        "AppKit",
        "CoreGraphics",
        "CoreMedia",
        "CoreVideo",
        "IOSurface",
        "QuartzCore",
        "ScreenCaptureKit",
    ] {
        println!("cargo:rustc-link-lib=framework={fw}");
    }

    // Link Swift standard library runtime paths
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    if let Ok(output) = std::process::Command::new("xcrun")
        .args(["--show-sdk-path"])
        .output()
    {
        if output.status.success() {
            let sdk = String::from_utf8_lossy(&output.stdout).trim().to_string();
            println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
        }
    }
}
