fn main() {
    println!("cargo::rustc-check-cfg=cfg(local_model)");
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        apple_model();
    }
}

#[cfg(target_os = "macos")]
fn apple_model() {
    use std::{env, path::PathBuf, process::Command};

    println!("cargo::rerun-if-changed=src/naming/Apple.swift");
    println!("cargo::rerun-if-env-changed=DEVELOPER_DIR");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let swift = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .unwrap();
    let compiler = PathBuf::from(String::from_utf8(swift.stdout).unwrap().trim());
    let Some(toolchain) = compiler.parent().and_then(|dir| dir.parent()) else {
        println!("cargo::warning=Swift unavailable, using shelf counts");
        return;
    };
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("aarch64") {
        return;
    }
    let object = out.join("Apple.o");
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc"])
        .args([
            "-parse-as-library",
            "-O",
            "-emit-object",
            "-target",
            "arm64-apple-macosx11.0",
            "-module-cache-path",
        ])
        .arg(out.join("swift-cache"))
        .args(["src/naming/Apple.swift", "-o"])
        .arg(&object)
        .status()
        .unwrap();
    assert!(status.success(), "Swift bridge failed to compile");
    println!(
        "cargo::rustc-link-search=native={}",
        toolchain.join("lib/swift/macosx").display()
    );
    println!("cargo::rustc-link-search=native=/usr/lib/swift");
    println!("cargo::rustc-link-arg={}", object.display());
    println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo::rustc-cfg=local_model");
}
