use std::{fs::OpenOptions, io, sync::Arc};

use flate2::bufread::GzDecoder;

use super::MediaTools;

include!(concat!(env!("OUT_DIR"), "/media_payload.rs"));

pub(super) fn open() -> Result<MediaTools, String> {
    unpack().map_err(|error| format!("No se pudo preparar el motor de video incluido: {error}"))
}

fn unpack() -> io::Result<MediaTools> {
    let dir = tempfile::Builder::new().prefix("tajo-media-").tempdir()?;
    for &(name, data) in FILES {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.path().join(name))?;
        io::copy(&mut GzDecoder::new(data), &mut file)?;
    }
    Ok(MediaTools {
        ffmpeg: dir.path().join("ffmpeg.exe"),
        ffprobe: dir.path().join("ffprobe.exe"),
        _runtime: Arc::new(dir),
    })
}
