fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=macos/sck_audio.m");
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let obj_path = out_dir.join("sck_audio.o");
        let lib_path = out_dir.join("libfolio_sck_audio.a");
        let target = std::env::var("TARGET").unwrap_or_default();
        let clang_target = match target.as_str() {
            "aarch64-apple-darwin" => Some("arm64-apple-macos13.0"),
            "x86_64-apple-darwin" => Some("x86_64-apple-macos13.0"),
            _ => None,
        };

        let mut clang_cmd = std::process::Command::new("clang");
        if let Some(ct) = clang_target {
            clang_cmd.args(["-target", ct]);
        }
        let clang_out = clang_cmd
            .args([
                "-fobjc-arc",
                "-O2",
                "-Wall",
                "-Wextra",
                "-c",
                "macos/sck_audio.m",
                "-o",
            ])
            .arg(&obj_path)
            .output()
            .expect("Failed to execute clang to compile macos/sck_audio.m");

        if !clang_out.status.success() {
            let stdout = String::from_utf8_lossy(&clang_out.stdout);
            let stderr = String::from_utf8_lossy(&clang_out.stderr);
            panic!(
                "clang failed compiling macos/sck_audio.m ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                clang_out.status
            );
        }

        let ar_out = std::process::Command::new("ar")
            .arg("rcs")
            .arg(&lib_path)
            .arg(&obj_path)
            .output()
            .expect("Failed to execute ar to archive libfolio_sck_audio.a");

        if !ar_out.status.success() {
            let stdout = String::from_utf8_lossy(&ar_out.stdout);
            let stderr = String::from_utf8_lossy(&ar_out.stderr);
            panic!(
                "ar failed archiving libfolio_sck_audio.a ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                ar_out.status
            );
        }

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=folio_sck_audio");
        println!("cargo:rustc-link-lib=objc");
        println!("cargo:rustc-link-lib=framework=ScreenCaptureKit");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }

    tauri_build::build();
}
