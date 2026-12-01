use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=TAJO_MEDIA_DIR");
    println!("cargo:rerun-if-env-changed=TAJO_WINDRES");
    println!("cargo:rerun-if-changed=build.rs");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if !windows || env::var_os("CARGO_FEATURE_PORTABLE_WINDOWS").is_none() {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dir =
        PathBuf::from(env::var_os("TAJO_MEDIA_DIR").expect("Falta TAJO_MEDIA_DIR (ver README.md)"))
            .canonicalize()
            .expect("No se pudo abrir la carpeta del motor empaquetado");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files = fs::read_dir(&dir)
        .expect("No se pudo enumerar el motor")
        .map(|e| e.expect("Entrada inválida").path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "gz"))
        .collect::<Vec<_>>();
    files.sort();
    let mut body = String::from("static FILES: &[(&str, &[u8])] = &[\n");
    let mut exe = (false, false);
    for path in files {
        let file = path
            .file_stem()
            .and_then(|n| n.to_str())
            .expect("Nombre de recurso inválido");
        assert!(
            file.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        );
        match file {
            "ffmpeg.exe" => exe.0 = true,
            "ffprobe.exe" => exe.1 = true,
            _ => assert!(file.ends_with(".dll"), "Recurso inesperado: {file}"),
        }
        body.push_str(&format!("    ({file:?}, include_bytes!({path:?})),\n"));
    }
    assert!(
        exe.0 && exe.1,
        "TAJO_MEDIA_DIR requiere ffmpeg.exe.gz y ffprobe.exe.gz"
    );
    body.push_str("];\n");
    fs::write(out.join("media_payload.rs"), body).expect("No se pudo generar la carga de recursos");

    println!("cargo:rerun-if-changed=assets/tajo.ico");
    println!("cargo:rerun-if-changed=assets/tajo.rc");
    let windres =
        env::var_os("TAJO_WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
    let resource_file = out.join("tajo-res.o");
    let status = Command::new(windres)
        .args(["-I", "assets", "-i", "assets/tajo.rc", "-O", "coff", "-o"])
        .arg(&resource_file)
        .status()
        .expect("No se pudo ejecutar windres (ver TAJO_WINDRES)");
    assert!(status.success(), "No se pudo compilar el icono de Windows");
    println!("cargo:rustc-link-arg={}", resource_file.display());
}
