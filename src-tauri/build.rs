fn main() {
    // screencapturekit's Swift bridge needs the system Swift runtime at load
    // time. The crate emits this rpath itself, but link args from a
    // dependency's build script never reach our binaries, so without it the
    // app aborts on launch with "Library not loaded: libswift_Concurrency".
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        // And its compatibility libraries, which only a debug build asks for.
        // They come with Apple's tools, beside the compiler.
        if let Some(lib) = swift_libraries() {
            println!("cargo:rustc-link-search=native={}", lib.display());
        }
    }
    tauri_build::build()
}

fn swift_libraries() -> Option<std::path::PathBuf> {
    let found = std::process::Command::new("xcrun").args(["--find", "swiftc"]).output().ok()?;
    let compiler = std::path::PathBuf::from(String::from_utf8(found.stdout).ok()?.trim());
    let lib = compiler.parent()?.parent()?.join("lib/swift/macosx");
    lib.is_dir().then_some(lib)
}
