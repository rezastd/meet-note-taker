fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=macos/sck_audio.swift");
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let out_bin = out_dir.join("folio-sck-audio");
        let status = std::process::Command::new("swiftc")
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
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-env=FOLIO_SCK_HELPER={}", out_bin.display());
            }
            Ok(s) => {
                println!(
                    "cargo:warning=swiftc failed ({s}); ScreenCaptureKit helper disabled"
                );
                println!("cargo:rustc-env=FOLIO_SCK_HELPER=");
            }
            Err(e) => {
                println!(
                    "cargo:warning=swiftc not available ({e}); ScreenCaptureKit helper disabled"
                );
                println!("cargo:rustc-env=FOLIO_SCK_HELPER=");
            }
        }
    }

    tauri_build::build();
}
