fn main() {
    println!("cargo:rerun-if-changed=Voice.swift");
    let out = std::env::var("OUT_DIR").unwrap();
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("Unsupported macOS architecture"),
    };
    let tool = std::process::Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .unwrap();
    let swift = std::path::Path::new(std::str::from_utf8(&tool.stdout).unwrap().trim());
    let libs = swift
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/swift/macosx");
    assert!(std::process::Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc"])
        .args([
            "-target",
            &format!("{arch}-apple-macos13.0"),
            "-parse-as-library",
            "-O",
            "-emit-library",
            "-static",
            "Voice.swift",
            "-o",
            &format!("{out}/libvoice.a")
        ])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-search=native={}", libs.display());
    println!("cargo:rustc-link-lib=static=voice");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    // Generate assets once before Cargo compiles the desktop and lifecycle
    // targets in parallel. Both include the same compressed files.
    let attributes = tauri_build::Attributes::new().codegen(tauri_build::CodegenContext::new());
    tauri_build::try_build(attributes).expect("failed to build the Cadence context");
}
