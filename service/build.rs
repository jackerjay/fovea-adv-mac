use std::{env, path::PathBuf, process::Command};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

        let files = [
            "../platform/macos/DevicePort.swift",
            "../platform/macos/DeviceRadio.swift",
        ];
        let audio = "../platform/macos/VoiceOutput.m";
        for path in [audio, "../mac/ADVAudioDevices.h"] {
            println!("cargo:rerun-if-changed={path}");
        }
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
                "FoveaService",
            ])
            .args(files)
            .arg("-o")
            .arg(out.join("libFoveaService.a"))
            .status()
            .expect("swiftc");
        assert!(exit.success(), "macOS extension failed");
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=FoveaService");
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

        let obj = out.join("voice.o");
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
        assert!(clang.success(), "audio extension failed");
        println!("cargo:rustc-link-arg={}", obj.display());
        for framework in [
            "Foundation",
            "CoreAudio",
            "AudioToolbox",
            "IOKit",
            "CoreBluetooth",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
