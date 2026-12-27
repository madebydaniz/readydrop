fn main() {
    println!("cargo::rerun-if-env-changed=RD_BUILD");
    for path in [".git/HEAD", ".git/packed-refs"] {
        if std::path::Path::new(path).exists() {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    if let Ok(head) = std::fs::read_to_string(".git/HEAD")
        && let Some(branch) = head.trim().strip_prefix("ref: ")
    {
        println!("cargo::rerun-if-changed=.git/{branch}");
    }
    let build = std::env::var("RD_BUILD")
        .ok()
        .or_else(|| {
            let out = std::process::Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        })
        .unwrap_or_else(|| "local".into());
    println!("cargo::rustc-env=RD_BUILD={build}");
    println!("cargo::rustc-check-cfg=cfg(local_model)");
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        apple_model();
    }
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_model();
    }
}

#[cfg(target_os = "macos")]
fn apple_model() {
    use std::{env, path::PathBuf, process::Command};

    println!("cargo::rerun-if-changed=src/platform/macos/Apple.swift");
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
        .args(["src/platform/macos/Apple.swift", "-o"])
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

#[cfg(windows)]
fn windows_model() {
    use std::{env, path::PathBuf};

    println!("cargo::rerun-if-env-changed=READYDROP_WINDOWS_AI_METADATA");
    println!("cargo::rerun-if-env-changed=NUGET_PACKAGES");
    let metadata = env::var_os("READYDROP_WINDOWS_AI_METADATA")
        .map(PathBuf::from)
        .or_else(|| {
            let packages = env::var_os("NUGET_PACKAGES")
                .map(PathBuf::from)
                .or_else(|| {
                    env::var_os("USERPROFILE")
                        .map(|home| PathBuf::from(home).join(".nuget/packages"))
                })?;
            let installed = packages.join("microsoft.windowsappsdk.ai/2.7.2/metadata");
            installed.is_dir().then_some(installed)
        });
    let Some(metadata) = metadata else {
        println!("cargo::warning=Windows AI SDK metadata unavailable, using shelf counts");
        return;
    };
    println!("cargo::rerun-if-changed={}", metadata.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("windows_ai.rs");
    // Omit unsupported overloads and their dependencies, including model installation.
    let _skipped_overloads = windows_bindgen::bindgen([
        "--in",
        "default",
        metadata.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--no-allow",
        "--flat",
        "--filter",
        "Microsoft.Windows.AI.AIFeatureReadyState",
        "Microsoft.Windows.AI.Text.LanguageModel",
        "Microsoft.Windows.AI.Text.LanguageModelResponseResult",
        "Microsoft.Windows.AI.Text.LanguageModelResponseStatus",
    ]);
    println!("cargo::rustc-cfg=local_model");
}
