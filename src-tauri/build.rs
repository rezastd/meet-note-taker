fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=macos/sck_audio.swift");
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let out_bin = out_dir.join("folio-sck-audio");
        let output = std::process::Command::new("swiftc")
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
    }

    tauri_build::build();
}
