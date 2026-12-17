fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=macos/sck_audio.swift");
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let out_bin = out_dir.join("folio-sck-audio");
        let target = std::env::var("TARGET").unwrap_or_default();
        let swift_target = match target.as_str() {
            "aarch64-apple-darwin" => Some("arm64-apple-macos13.0"),
            "x86_64-apple-darwin" => Some("x86_64-apple-macos13.0"),
            _ => None,
        };

        let mut cmd = std::process::Command::new("swiftc");
        if let Some(st) = swift_target {
            cmd.args(["-target", st]);
        }
        let output = cmd
            .args([
                "-O",
                "-framework",
                "ScreenCaptureKit",
                "-framework",
                "CoreMedia",
                "-framework",
                "Foundation",
                "macos/sck_audio.swift",
                "-o",
            ])
            .arg(&out_bin)
            .output()
            .expect("Failed to execute swiftc to compile macos/sck_audio.swift");

        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            panic!(
                "swiftc failed compiling macos/sck_audio.swift ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                output.status
            );
        }

        println!("cargo:rustc-env=FOLIO_SCK_HELPER={}", out_bin.display());
        if !target.is_empty() {
            if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
                let binaries_dir = std::path::PathBuf::from(manifest_dir).join("binaries");
                if let Err(e) = std::fs::create_dir_all(&binaries_dir) {
                    println!("cargo:warning=failed to create binaries dir: {e}");
                } else {
                    let sidecar_path =
                        binaries_dir.join(format!("folio-sck-audio-{target}"));
                    if let Err(e) = std::fs::copy(&out_bin, &sidecar_path) {
                        println!(
                            "cargo:warning=failed to copy sidecar to {}: {e}",
                            sidecar_path.display()
                        );
                    }
                }
            }
        }
    }

    tauri_build::build();
}
