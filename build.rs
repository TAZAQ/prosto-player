use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("TARGET").unwrap() != "x86_64-pc-windows-gnu" {
        return;
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=packaging/player.rc");
    let obj = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("player.o");
    let windres = if cfg!(windows) {
        "windres"
    } else {
        "x86_64-w64-mingw32-windres"
    };
    let status = Command::new(windres)
        .args(["packaging/player.rc", "-O", "coff", "-o"])
        .arg(&obj)
        .status()
        .expect("failed to run MinGW windres");
    assert!(status.success(), "failed to embed Windows icon");
    println!("cargo:rustc-link-arg-bin=prosto-player={}", obj.display());
}
