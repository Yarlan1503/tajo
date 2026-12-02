//! Abrir un archivo o una carpeta con la aplicación predeterminada del sistema.
//!
//! Ambas funciones crean un hilo y devuelven inmediatamente un `JoinHandle`.
//! El `Result` exterior indica si se pudo crear el hilo; el resultado del hilo
//! indica si el sistema aceptó la apertura (no que la aplicación siga abierta).
//! No se debe llamar a `join` desde el hilo de interfaz mientras esté trabajando:
//! se puede comprobar `is_finished()` en cada actualización y entonces llamar a
//! `join()`. Si no se necesita el resultado, se puede descartar el handle.
//!
//! Integración: declarar `mod os_open;` y llamar, por ejemplo,
//! `os_open::open_file(path)` o `os_open::open_folder(folder)`.

use std::{
    io,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};

/// Resultado de iniciar el hilo; su resultado indica si se aceptó la apertura.
pub type OpenTask = io::Result<JoinHandle<io::Result<()>>>;

/// Abre un archivo existente con su aplicación predeterminada.
pub fn open_file(path: impl AsRef<Path>) -> OpenTask {
    start(path.as_ref().to_owned(), Expected::File)
}

/// Abre una carpeta existente en el gestor de archivos predeterminado.
pub fn open_folder(path: impl AsRef<Path>) -> OpenTask {
    start(path.as_ref().to_owned(), Expected::Folder)
}

#[derive(Clone, Copy)]
enum Expected {
    File,
    Folder,
}

fn start(path: PathBuf, expected: Expected) -> OpenTask {
    thread::Builder::new()
        .name("os-open".into())
        .spawn(move || {
            let path = absolute_path(&path)?;
            let metadata = std::fs::metadata(&path)?;
            let valid = match expected {
                Expected::File => metadata.is_file(),
                Expected::Folder => metadata.is_dir(),
            };
            if !valid {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "El tipo de ruta no corresponde al solicitado",
                ));
            }
            platform_open(&path)
        })
}

// An absolute path avoids leading `-` option confusion in external openers and
// keeps file names containing spaces, Unicode or shell metacharacters literal.
fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "La ruta está vacía",
        ));
    }
    std::path::absolute(path)
}

#[cfg(windows)]
fn platform_open(path: &Path) -> io::Result<()> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "La ruta contiene NUL",
        ));
    }
    wide.push(0);
    // Shell extensions may require COM in a single-threaded apartment. This is
    // a fresh worker thread; balance both S_OK and S_FALSE with CoUninitialize.
    let hr = unsafe { CoInitializeEx(ptr::null_mut(), 2) }; // COINIT_APARTMENTTHREADED
    if hr < 0 {
        return Err(io::Error::other(format!(
            "CoInitializeEx falló: 0x{:08X}",
            hr as u32
        )));
    }
    // No cmd.exe, parameters or shell interpolation: the filename is one UTF-16
    // argument. ShellExecuteW opens the associated application or folder.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    unsafe { CoUninitialize() };
    if result <= 32 {
        Err(io::Error::other(format!(
            "ShellExecuteW falló (código {result})"
        )))
    } else {
        Ok(())
    }
}

#[cfg(unix)]
fn platform_open(path: &Path) -> io::Result<()> {
    use std::process::{Command, Stdio};
    launch_unix(path, |program, args| {
        let status = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{program} terminó con {status}")))
        }
    })
}

#[cfg(unix)]
fn launch_unix<F>(path: &Path, mut launch: F) -> io::Result<()>
where
    F: FnMut(&str, &[&std::ffi::OsStr]) -> io::Result<()>,
{
    use std::ffi::OsStr;
    match launch("xdg-open", &[path.as_os_str()]) {
        Ok(()) => Ok(()),
        Err(first) => launch("gio", &[OsStr::new("open"), path.as_os_str()])
            .map_err(|second| io::Error::other(format!("xdg-open: {first}; gio open: {second}"))),
    }
}

#[cfg(not(any(windows, unix)))]
fn platform_open(_path: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Plataforma no compatible",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_becomes_absolute_without_losing_characters() {
        let name = Path::new("-vídeo con espacios & más.mp4");
        let result = absolute_path(name).unwrap();
        assert!(result.is_absolute());
        assert_eq!(result.file_name(), name.file_name());
        assert!(absolute_path(Path::new("")).is_err());
    }

    #[test]
    fn missing_path_and_wrong_kind_are_reported_by_worker() {
        let missing =
            std::env::temp_dir().join(format!("tajo-os-open-missing-{}", std::process::id()));
        assert_eq!(
            open_file(&missing)
                .unwrap()
                .join()
                .unwrap()
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            open_file(std::env::temp_dir())
                .unwrap()
                .join()
                .unwrap()
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        let current_exe = std::env::current_exe().unwrap();
        assert_eq!(
            open_folder(current_exe)
                .unwrap()
                .join()
                .unwrap()
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_passes_one_literal_path_and_falls_back_to_gio() {
        use std::ffi::{OsStr, OsString};
        let path = Path::new("/tmp/-vídeo & espacios.mp4");
        let mut calls: Vec<(String, Vec<OsString>)> = Vec::new();
        launch_unix(path, |program, args| {
            calls.push((
                program.into(),
                args.iter().map(|arg| (*arg).to_owned()).collect(),
            ));
            if program == "xdg-open" {
                Err(io::Error::new(io::ErrorKind::NotFound, "ausente"))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(calls[0].0, "xdg-open");
        assert_eq!(calls[0].1, vec![path.as_os_str()]);
        assert_eq!(calls[1].0, "gio");
        assert_eq!(calls[1].1, vec![OsStr::new("open"), path.as_os_str()]);
    }

    #[cfg(unix)]
    #[test]
    fn unix_reports_both_failures_and_stops_after_success() {
        let path = Path::new("/tmp/example");
        let mut calls = 0;
        launch_unix(path, |_, _| {
            calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, 1);
        let error = launch_unix(path, |program, _| Err(io::Error::other(program.to_owned())))
            .unwrap_err()
            .to_string();
        assert!(error.contains("xdg-open"));
        assert!(error.contains("gio"));
    }
}
