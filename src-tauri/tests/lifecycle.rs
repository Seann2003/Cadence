// Run the same desktop entry point on the main thread, with only test data.
#![allow(dead_code, unused_imports)]
#[cfg(not(test))]
compile_error!("The native lifecycle harness requires cfg(test).");
include!("../src/main.rs");
