//! Pilnuje, żeby gotowa biblioteka sherpa-onnx była dokładnie tą, którą sprawdziliśmy.
//!
//! Pobiera ją skrypt pakietu `sherpa-onnx-sys`, bez sprawdzania sumy. Dzięki `links` w tym pakiecie
//! jego skrypt kończy się przed naszym, a kod biblioteki nie działa podczas budowania,
//! więc błąd tutaj wystarcza: nie powstanie ani program, ani testy.
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

/// Nowa wersja: zmień `sherpa-onnx-sys` w Cargo.toml i sumy tutaj (`digest` w wydaniu na GitHubie, porównaj z pobranym plikiem).
const KNOWN: [(&str, &str); 2] = [
    ("sherpa-onnx-v2.0.4-linux-x64-static-lib.tar.bz2", "26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed"),
    ("sherpa-onnx-v2.0.4-win-x64-static-MT-Release-lib.tar.bz2", "e20324f24f74efd6977b7b17bd21f0304e019c49f57f03fc81b40302c29a2be3"),
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    println!("cargo:rerun-if-env-changed=SHERPA_ONNX_LIB_DIR");
    if env::var_os("SHERPA_ONNX_LIB_DIR").is_some() {
        println!("cargo:warning=SHERPA_ONNX_LIB_DIR: własna biblioteka sherpa-onnx, jej suma nie jest sprawdzana");
        return;
    }
    // Ten sam katalog, który wybiera sherpa-onnx-sys.
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let target = env::var_os("CARGO_TARGET_DIR").map(PathBuf::from)
        .or_else(|| out.ancestors().find(|p| p.ends_with("target")).map(PathBuf::from))
        .unwrap_or(out);
    let dir = target.join("sherpa-onnx-prebuilt");
    println!("cargo:rerun-if-changed={}", dir.display());

    let system = match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => "-linux-x64-",
        Ok("windows") => "-win-x64-",
        other => panic!("Brak sumy sherpa-onnx dla systemu {other:?}. Dodaj ją w crates/core/build.rs"),
    };
    let mut found = false;
    // Także pliki innych wersji: nieznany plik mógł trafić do programu.
    for file in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).map(|f| f.expect("plik").path()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !name.ends_with(".tar.bz2") {
            continue;
        }
        println!("cargo:rerun-if-changed={}", file.display());
        let Some((_, want)) = KNOWN.iter().find(|(n, _)| *n == name) else {
            panic!("Nieznana biblioteka {}. Dodaj jej sumę w crates/core/build.rs albo usuń plik i katalog o tej nazwie", file.display());
        };
        let got: String = Sha256::digest(fs::read(&file).expect("biblioteka")).iter().map(|b| format!("{b:02x}")).collect();
        assert!(got == *want, "Suma SHA-256 się nie zgadza: {}\n  jest:     {got}\n  powinna:  {want}", file.display());
        found |= name.contains(system);
    }
    assert!(found, "Nie ma pobranej biblioteki sherpa-onnx w {}, więc nie da się jej sprawdzić. Usuń ten katalog, uruchom `cargo clean -p sherpa-onnx-sys` i zbuduj jeszcze raz", dir.display());
}
