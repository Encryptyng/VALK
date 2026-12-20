// Shared by the two desktop binaries built with the workspace's MinGW toolchain.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let resource = "valk";
    println!("cargo:rerun-if-changed=../../branding/{resource}.ico");
    println!("cargo:rerun-if-changed=../../branding/{resource}.rc");
    if env::var("TARGET").unwrap() != "x86_64-pc-windows-gnu" {
        return;
    }
    // Windowed debug builds keep large renderer temporaries on the main thread.
    if env::var("CARGO_PKG_NAME").as_deref() == Ok("valkyria-muninn") && env::var("PROFILE").as_deref() == Ok("debug") {
        let flags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
        let option = if flags.split('\x1f').any(|flag| flag.ends_with("linker-flavor=ld")) {
            "--stack=33554432"
        } else {
            "-Wl,--stack,33554432"
        };
        println!("cargo:rustc-link-arg-bin=valkyria-muninn={option}");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("valk.o");
    let mut path = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    path.push(r"C:\msys64\mingw64\bin".into());
    let Some(windres) = path
        .iter()
        .map(|dir| dir.join("windres.exe"))
        .find(|p| p.is_file())
    else {
        println!("cargo:warning=windres not found, skipping Windows executable icon");
        return;
    };
    path.insert(0, windres.parent().unwrap().to_owned());
    let status = Command::new(windres)
        .env("PATH", env::join_paths(path).unwrap())
        .current_dir("../../branding")
        .arg(format!("{resource}.rc"))
        .args(["-O", "coff", "-o"])
        .arg(&output)
        .status()
        .expect("run windres");
    assert!(status.success(), "failed to embed Valk icon");
    println!("cargo:rustc-link-arg-bins={}", output.display());
}
