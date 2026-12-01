use std::path::PathBuf;

pub enum Pick {
    Open,
    Save { folder: PathBuf, name: String },
}

#[cfg(windows)]
pub fn pick(request: Pick) -> Result<Option<PathBuf>, String> {
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
        ptr,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_DONTADDTORECENT,
        OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_NOTESTFILECREATE,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let mut buffer = vec![0u16; 32_768];
    let save = matches!(request, Pick::Save { .. });
    let (title, filter, directory) = match request {
        Pick::Open => ("Abrir video\0", "Todos los archivos\0*.*\0\0", None),
        Pick::Save { folder, name } => {
            let name: Vec<_> = name.encode_utf16().collect();
            if name.len() >= buffer.len() {
                return Err("El nombre de salida es demasiado largo.".into());
            }
            buffer[..name.len()].copy_from_slice(&name);
            let directory: Vec<_> = folder.as_os_str().encode_wide().chain([0]).collect();
            (
                "Guardar fragmento\0",
                "Video MP4\0*.mp4\0\0",
                Some(directory),
            )
        }
    };
    let title: Vec<_> = title.encode_utf16().collect();
    let filter: Vec<_> = filter.encode_utf16().collect();
    let extension = [b'm' as u16, b'p' as u16, b'4' as u16, 0];
    let mut opts = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrTitle: title.as_ptr(),
        lpstrInitialDir: directory.as_ref().map_or(ptr::null(), |dir| dir.as_ptr()),
        lpstrDefExt: if save {
            extension.as_ptr()
        } else {
            ptr::null()
        },
        Flags: OFN_EXPLORER
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_NOTESTFILECREATE
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // The mutable path buffer is sized in UTF-16 units; all other pointers refer to
    // terminated buffers that stay alive during the synchronous Win32 call.
    let selected = unsafe {
        if save {
            GetSaveFileNameW(&mut opts)
        } else {
            GetOpenFileNameW(&mut opts)
        }
    };
    if selected == 0 {
        // Only valid immediately after GetOpenFileNameW/GetSaveFileNameW fails.
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!(
                "Falló el selector de archivos de Windows (0x{error:X})."
            ))
        };
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Ok(Some(OsString::from_wide(&buffer[..end]).into()))
}

#[cfg(target_os = "linux")]
pub fn pick(request: Pick) -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, process::Command};

    let mut dialog = Command::new("zenity");
    dialog.arg("--file-selection").arg("--modal");
    match request {
        Pick::Open => {
            dialog.arg("--title=Abrir video");
        }
        Pick::Save { folder, name } => {
            let mut name_arg = OsString::from("--filename=");
            name_arg.push(folder.join(name));
            dialog
                .args(["--save", "--title=Guardar fragmento"])
                .arg(name_arg);
        }
    }
    let mut output = dialog.output().map_err(|error| {
        format!("No se pudo abrir el selector de archivos (Zenity): {error}. En Fedora: sudo dnf install zenity")
    })?;
    match output.status.code() {
        Some(0) => {
            if output.stdout.last() == Some(&b'\n') {
                output.stdout.pop();
            }
            Ok((!output.stdout.is_empty()).then(|| OsString::from_vec(output.stdout).into()))
        }
        Some(1) => Ok(None),
        _ => Err(format!(
            "Falló el selector de archivos: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}
