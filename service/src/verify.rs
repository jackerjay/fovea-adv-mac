//! Read-only verification. This command has no device, filesystem or network access.
use fovea_adv_core::firmware::{Channel, Package, Release, HEADER, MAX_IMAGE, MAX_MANIFEST};
use serde_json::json;
use std::{
    io::{self, Read},
    process::ExitCode,
};

pub fn run(action: &str, arg: &str) -> ExitCode {
    let limit = if action == "--verify-package" {
        HEADER + MAX_IMAGE
    } else {
        MAX_MANIFEST
    };
    let mut input = Vec::new();
    if io::stdin()
        .take(limit as u64 + 1)
        .read_to_end(&mut input)
        .is_err()
        || input.len() > limit
    {
        eprintln!("Fovea ADV: invalid input size");
        return ExitCode::FAILURE;
    }
    let result = match (action, arg) {
        ("--verify-package", s) => {
            let Ok(current) = s.parse::<u32>() else {
                return ExitCode::from(64);
            };
            Package::verify(input,current).map(|p| json!({"verified":true,"build":p.build(),"version":p.version(),"bytes":p.image().len()+HEADER,"sha256":p.checksum()}))
        }
        ("--verify-channel", name @ ("tested" | "preview")) => {
            let channel = if name == "tested" {
                Channel::Tested
            } else {
                Channel::Preview
            };
            Release::verify(&input,channel).map(|r|json!({"verified":true,"channel":name,"build":r.build(),"version":r.version(),"bytes":r.bytes(),"sha256":r.checksum(),"path":r.package_path()}))
        }
        _ => return ExitCode::from(64),
    };
    match result {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Fovea ADV: verification rejected ({e:?})");
            ExitCode::FAILURE
        }
    }
}
