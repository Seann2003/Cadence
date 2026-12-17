fn main() {
    // Generate assets once before Cargo compiles the desktop and lifecycle
    // targets in parallel. Both include the same compressed files.
    let attributes = tauri_build::Attributes::new().codegen(tauri_build::CodegenContext::new());
    tauri_build::try_build(attributes).expect("failed to build the Cadence context");
}
