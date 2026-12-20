//! Для Windows вшивает в exe значок и сведения о программе (assets/icon/app.rc) через windres из MinGW.
//! Программа `windres` берётся из переменной WINDRES, иначе x86_64-w64-mingw32-windres или просто windres.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/app.rc");
    println!("cargo:rerun-if-changed=assets/icon/ytpmic.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    if !target.contains("gnu") {
        println!("cargo:warning=значок не вшит: сборка не через MinGW (нужен windres)");
        return;
    }
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icon");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ytpmic_res.o");
    let candidates: Vec<String> = match std::env::var("WINDRES") {
        Ok(w) => vec![w],
        Err(_) => vec!["x86_64-w64-mingw32-windres".into(), "windres".into()],
    };
    for windres in candidates {
        let status = Command::new(&windres).current_dir(&dir).args(["app.rc", "-O", "coff", "-o"]).arg(&out).status();
        if matches!(status, Ok(s) if s.success()) {
            // объектный файл целиком, а не библиотекой: иначе компоновщик выбросит ресурсы без ссылок на них
            println!("cargo:rustc-link-arg-bins={}", out.display());
            return;
        }
    }
    println!("cargo:warning=значок не вшит: windres не сработал");
}
