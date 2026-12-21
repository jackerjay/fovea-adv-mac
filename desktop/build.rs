use std::{env, path::PathBuf, process::Command};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

        let files = [
            "../mac/app/TrayState.swift",
            "../mac/app/MenuBar.swift",
            "../platform/macos/TrayExtension.swift",
            "../platform/macos/MainWindow.swift",
            "../platform/macos/Recovery.swift",
            "../platform/macos/Service.swift",
            "../platform/macos/Drive.swift",
            "../mac/app/UpdatePackage.swift",
            "../mac/app/FirmwareChannel.swift",
            "../mac/app/UpdateSession.swift",
            "../platform/macos/DesktopChannel.swift",
            "../platform/macos/Updates.swift",
        ];
        for source in files {
            println!("cargo:rerun-if-changed={source}");
        }
        let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            _ => panic!("unsupported Mac target"),
        };
        let exit = Command::new("xcrun")
            .args([
                "swiftc",
                "-emit-library",
                "-static",
                "-swift-version",
                "5",
                "-O",
                "-target",
                &format!("{arch}-apple-macosx14.0"),
                "-module-name",
                "FoveaMac",
            ])
            .args(files)
            .arg("-o")
            .arg(out.join("libFoveaMac.a"))
            .status()
            .expect("swiftc");
        assert!(exit.success(), "macOS extension failed");
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=FoveaMac");
        let swift = Command::new("xcrun")
            .args(["--find", "swiftc"])
            .output()
            .unwrap();
        let compiler = PathBuf::from(std::str::from_utf8(&swift.stdout).unwrap().trim());
        let lib = compiler
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("lib/swift/macosx");
        println!("cargo:rustc-link-search=native={}", lib.display());
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        let audio = "../platform/macos/AudioSetup.m";
        println!("cargo:rerun-if-changed={audio}");
        println!("cargo:rerun-if-changed=../mac/ADVAudioDevices.h");
        let obj = out.join("setup.o");
        let clang = Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-mmacosx-version-min=14.0",
                "-Wall",
                "-Werror",
                "-fobjc-arc",
                "-O2",
                "-c",
                audio,
                "-o",
            ])
            .arg(&obj)
            .status()
            .expect("clang");
        assert!(clang.success(), "Core Audio setup failed");
        println!("cargo:rustc-link-arg={}", obj.display());
        println!("cargo:rustc-link-lib=framework=CoreAudio");
    }
    println!("cargo:rerun-if-changed=../.build/desktop/ui");
    tauri_build::build()
}
