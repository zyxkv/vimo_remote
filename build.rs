use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "macos" {
        compile_voice();
    }
    tauri_build::build();
}

fn compile_voice() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("macos/VoiceBridge.swift");
    let keys = manifest.join("macos/KeyBridge.swift");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", keys.display());

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dylib = out.join("libvibe_voice.dylib");
    let output = Command::new("swiftc")
        .args([
            "-parse-as-library",
            "-emit-library",
            "-O",
            "-module-name",
            "VibeVoice",
            "-framework",
            "AppKit",
            "-framework",
            "IOKit",
            "-framework",
            "ApplicationServices",
            "-Xlinker",
            "-install_name",
            "-Xlinker",
            "@executable_path/libvibe_voice.dylib",
            "-o",
        ])
        .arg(&dylib)
        .arg(&src)
        .arg(&keys)
        .output();

    match output {
        Ok(outp) if outp.status.success() => {
            let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
            let dest_dir = env::var("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| manifest.join("target"))
                .join(profile);
            let _ = std::fs::create_dir_all(&dest_dir);
            let dest = dest_dir.join("libvibe_voice.dylib");
            let _ = std::fs::copy(&dylib, dest);
            println!("cargo:rustc-link-search=native={}", out.display());
            println!("cargo:rustc-link-lib=dylib=vibe_voice");
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", out.display());
            println!("cargo:rustc-cfg=vibe_voice");
        }
        Ok(outp) => {
            let stderr = String::from_utf8_lossy(&outp.stderr);
            let stdout = String::from_utf8_lossy(&outp.stdout);
            println!(
                "cargo:warning=swiftc failed ({}); voice disabled",
                outp.status
            );
            for line in stderr.lines().chain(stdout.lines()) {
                println!("cargo:warning=swiftc: {line}");
            }
        }
        Err(err) => println!("cargo:warning=swiftc missing ({err}); voice disabled"),
    }
}
