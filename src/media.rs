use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(all(windows, feature = "portable-windows"))]
#[path = "embedded_media.rs"]
mod embedded;

pub const PREVIEW_WIDTH: usize = 800;
pub const PREVIEW_HEIGHT: usize = 450;

#[derive(Clone)]
pub struct MediaTools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    #[cfg(all(windows, feature = "portable-windows"))]
    _runtime: std::sync::Arc<tempfile::TempDir>,
}

#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub duration_ms: u64,
    pub has_audio: bool,
    openh264_bitrate: u64,
}

fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}

#[cfg(not(all(windows, feature = "portable-windows")))]
fn discover_tool(name: &str) -> Result<PathBuf, String> {
    let exe_name = format!("{}{}", name, std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join(&exe_name));
        candidates.push(dir.join("bin").join(&exe_name));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&paths).map(|dir| dir.join(&exe_name)));
    }
    candidates
        .into_iter()
        .find(|p| {
            p.is_file()
                && command(p)
                    .arg("-version")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
        })
        .ok_or_else(|| {
            format!("No se encontró {name}. Instálalo o colócalo junto a la aplicación.")
        })
}

fn local_file(path: &Path) -> Result<PathBuf, String> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("No se puede abrir el archivo: {e}"))?;
    if !path.is_file() {
        return Err("La entrada debe ser un archivo local.".into());
    }
    Ok(path)
}

pub(crate) fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

fn seek_input(cmd: &mut Command, local_path: &Path, at_ms: u64) {
    cmd.args([
        "-protocol_whitelist",
        "file,pipe",
        "-ss",
        &seconds(at_ms),
        "-i",
    ])
    .arg(local_path);
}

pub(crate) fn preview_filter(width: usize, height: usize) -> String {
    format!(
        "scale=w='if(gte(dar,{width}/{height}),{width},max(2,trunc({height}*dar/2)*2))'\
         :h='if(gte(dar,{width}/{height}),max(2,trunc({width}/dar/2)*2),{height})'\
         ,setsar=1,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black"
    )
}

fn duration(value: Option<&Value>) -> Option<u64> {
    let v = value?.as_str()?.parse::<f64>().ok()?;
    if v.is_finite() && v * 1000.0 >= 0.5 && v * 1000.0 < u64::MAX as f64 {
        Some((v * 1000.0).round() as u64)
    } else {
        None
    }
}
fn error_output(prefix: &str, stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    if text.trim().is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}: {}", text.trim())
    }
}

fn openh264_bitrate(stream: &Value) -> u64 {
    let width = stream["width"].as_u64().unwrap_or(1920) as f64;
    let height = stream["height"].as_u64().unwrap_or(1080) as f64;
    let fps = stream["avg_frame_rate"]
        .as_str()
        .and_then(|value| {
            let (num, den) = value.split_once('/')?;
            let fps = num.parse::<f64>().ok()? / den.parse::<f64>().ok()?;
            (fps.is_finite() && fps > 0.0).then_some(fps)
        })
        .unwrap_or(30.0);
    (0.14 * width * height * fps).clamp(650_000.0, 48_000_000.0) as u64
}

impl MediaTools {
    pub fn decode_command(&self, path: &Path, start_ms: u64) -> Result<Command, String> {
        let path = local_file(path)?;
        Ok(self.decode_local_command(&path, start_ms))
    }

    fn decode_local_command(&self, path: &Path, start_ms: u64) -> Command {
        let mut cmd = command(&self.ffmpeg);
        cmd.args(["-v", "error", "-nostdin"]);
        seek_input(&mut cmd, path, start_ms);
        cmd
    }

    #[cfg(not(all(windows, feature = "portable-windows")))]
    pub fn discover() -> Result<Self, String> {
        Ok(Self {
            ffmpeg: discover_tool("ffmpeg")?,
            ffprobe: discover_tool("ffprobe")?,
        })
    }

    #[cfg(all(windows, feature = "portable-windows"))]
    pub fn discover() -> Result<Self, String> {
        embedded::open()
    }

    #[cfg(test)]
    pub(crate) fn fixture_command(&self) -> Command {
        command(&self.ffmpeg)
    }

    pub fn probe(&self, path: &Path) -> Result<MediaInfo, String> {
        let path = local_file(path)?;
        let output = command(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-show_entries",
                "stream=codec_type,duration,width,height,avg_frame_rate:stream_disposition=attached_pic:format=duration",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
            .map_err(|e| format!("No se pudo ejecutar ffprobe: {e}"))?;
        if !output.status.success() {
            return Err(error_output("No se pudo analizar el video", &output.stderr));
        }
        let json: Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("Respuesta inválida de ffprobe: {e}"))?;
        let streams = json["streams"]
            .as_array()
            .ok_or("El archivo no contiene video.")?;
        let stream = streams
            .iter()
            .find(|s| {
                s["codec_type"] == "video"
                    && s["disposition"]["attached_pic"].as_u64().unwrap_or(0) == 0
            })
            .ok_or("El archivo no contiene video.")?;
        let duration_ms = duration(stream.get("duration"))
            .or_else(|| duration(json.get("format").and_then(|f| f.get("duration"))))
            .ok_or("No se pudo determinar la duración del video.")?;
        Ok(MediaInfo {
            duration_ms,
            has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
            openh264_bitrate: openh264_bitrate(stream),
        })
    }

    pub fn frame(&self, path: &Path, at_ms: u64, duration_ms: u64) -> Result<Vec<u8>, String> {
        let path = local_file(path)?;
        if duration_ms == 0 {
            return Err("La duración del video no es válida.".into());
        }
        // Seek just before EOF, retry earlier when the final frame is not addressable.
        let first = at_ms.min(duration_ms.saturating_sub(1));
        let mut positions = vec![first];
        if first >= duration_ms.saturating_sub(1200) {
            positions.extend([first.saturating_sub(100), first.saturating_sub(1000)]);
            positions.dedup();
        }
        let filter = preview_filter(PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let mut last_error = String::new();
        for pos in positions {
            let output = self
                .decode_local_command(&path, pos)
                // One output frame needs no rawvideo encoder frame threading.
                .args([
                    "-map",
                    "0:V:0",
                    "-frames:v",
                    "1",
                    "-threads:v",
                    "1",
                    "-vf",
                    &filter,
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .output()
                .map_err(|e| format!("No se pudo ejecutar ffmpeg: {e}"))?;
            if output.status.success() && output.stdout.len() == PREVIEW_WIDTH * PREVIEW_HEIGHT * 3
            {
                return Ok(output.stdout);
            }
            last_error = error_output("No se pudo obtener el fotograma", &output.stderr);
        }
        Err(last_error)
    }

    pub fn export(
        &self,
        input: &Path,
        output: &Path,
        start_ms: u64,
        end_ms: u64,
        info: &MediaInfo,
        mut progress: impl FnMut(u64),
    ) -> Result<(), String> {
        let input = local_file(input)?;
        if start_ms >= end_ms || end_ms > info.duration_ms || info.duration_ms == 0 {
            return Err("El intervalo de recorte no es válido.".into());
        }
        if output.exists() {
            return Err("El archivo de salida ya existe; no se sobrescribirá.".into());
        }
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = parent
            .canonicalize()
            .map_err(|e| format!("No se puede acceder a la carpeta de destino: {e}"))?;
        let name = output
            .file_name()
            .ok_or("El nombre de salida no es válido.")?;
        let target = parent.join(name);
        if target == input {
            return Err("No se puede sobrescribir el archivo original.".into());
        }
        let encoders = command(&self.ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .output()
            .map_err(|e| format!("No se pudo consultar ffmpeg: {e}"))?;
        if !encoders.status.success() {
            return Err(error_output(
                "No se pudieron consultar los codificadores",
                &encoders.stderr,
            ));
        }
        let encoders = String::from_utf8_lossy(&encoders.stdout);
        let has_encoder = |name: &str| {
            encoders
                .lines()
                .any(|line| line.split_whitespace().nth(1) == Some(name))
        };
        let codec = if has_encoder("libx264") {
            "libx264"
        } else if has_encoder("libopenh264") {
            "libopenh264"
        } else {
            return Err("FFmpeg no dispone de libx264 ni libopenh264 para exportar H.264.".into());
        };
        let temp = tempfile::Builder::new()
            .prefix(".tajo-")
            .suffix(".mp4")
            .tempfile_in(&parent)
            .map_err(|e| format!("No se pudo crear el archivo temporal: {e}"))?;
        let mut cmd = command(&self.ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        seek_input(&mut cmd, &input, start_ms);
        cmd.args([
            "-t",
            &seconds(end_ms - start_ms),
            "-map",
            "0:V:0",
            "-map",
            "0:a:0?",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            codec,
        ]);
        if codec == "libx264" {
            cmd.args(["-preset", "fast", "-crf", "18"]);
        } else {
            cmd.args(["-b:v", &info.openh264_bitrate.to_string()]);
        }
        cmd.args([
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
            "-nostats",
            "-f",
            "mp4",
        ])
        .arg(temp.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo iniciar la exportación: {e}"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or("No se pudo leer el error de FFmpeg.")?;
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut stderr = stderr;
            stderr.read_to_end(&mut bytes).map(|_| bytes)
        });
        let stdout = child
            .stdout
            .take()
            .ok_or("No se pudo leer el progreso de FFmpeg.")?;
        let mut read_error = None;
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => {
                    if let Some(v) = line.strip_prefix("out_time_us=")
                        && let Ok(us) = v.parse::<u64>()
                    {
                        progress((us / 1000).min(end_ms - start_ms));
                    }
                }
                Err(e) => {
                    read_error = Some(e);
                    let _ = child.kill();
                    break;
                }
            }
        }
        let status = child
            .wait()
            .map_err(|e| format!("No se pudo esperar a FFmpeg: {e}"))?;
        let stderr = reader
            .join()
            .map_err(|_| "No se pudo leer el error de FFmpeg.".to_string())?
            .map_err(|e| format!("No se pudo leer el error de FFmpeg: {e}"))?;
        if let Some(e) = read_error {
            return Err(format!("No se pudo leer el progreso: {e}"));
        }
        if !status.success() {
            return Err(error_output("Falló la exportación", &stderr));
        }
        let check = command(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "V:0",
                "-show_entries",
                "stream=nb_frames",
                "-of",
                "json",
            ])
            .arg(temp.path())
            .output()
            .map_err(|e| format!("No se pudo verificar la exportación: {e}"))?;
        if !check.status.success() {
            return Err(error_output(
                "No se pudo verificar la exportación",
                &check.stderr,
            ));
        }
        let json: Value = serde_json::from_slice(&check.stdout)
            .map_err(|e| format!("Verificación inválida: {e}"))?;
        let frame_count = json["streams"]
            .as_array()
            .and_then(|s| s.first())
            .and_then(|s| s["nb_frames"].as_str())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        if frame_count == 0 {
            return Err("La exportación no contiene fotogramas de video.".into());
        }
        temp.persist_noclobber(&target)
            .map_err(|e| format!("No se pudo guardar la salida sin sobrescribir: {}", e.error))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_and_duration_validation() {
        assert_eq!(seconds(1234), "1.234");
        assert_eq!(duration(Some(&Value::String("2.345".into()))), Some(2345));
        assert_eq!(duration(Some(&Value::String("NaN".into()))), None);
        assert_eq!(duration(Some(&Value::String("0".into()))), None);
    }

    #[test]
    fn seek_precedes_a_single_literal_input_path() {
        let mut cmd = Command::new("ffmpeg");
        seek_input(&mut cmd, Path::new("Muestra & ñ.mp4"), 1234);
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "-protocol_whitelist",
                "file,pipe",
                "-ss",
                "1.234",
                "-i",
                "Muestra & ñ.mp4",
            ]
        );
    }

    #[test]
    #[ignore = "requiere ffmpeg y ffprobe"]
    fn ffmpeg_real_export() {
        let tools = MediaTools::discover().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("fuente con espacios.mp4");
        let result = command(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=red:s=160x90:r=25:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=160x90:r=25:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-map",
                "2:a",
                "-c:v",
                "mpeg4",
                "-g",
                "75",
                "-c:a",
                "aac",
                "-shortest",
                "-y",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let info = tools.probe(&source).unwrap();
        assert!(info.has_audio);
        let red = tools.frame(&source, 200, info.duration_ms).unwrap();
        let blue = tools.frame(&source, 1600, info.duration_ms).unwrap();
        let pixel = (PREVIEW_WIDTH * 225 + 400) * 3;
        assert!(red[pixel] > red[pixel + 2] + 100);
        assert!(blue[pixel + 2] > blue[pixel] + 100);
        assert_eq!(
            tools
                .frame(&source, info.duration_ms, info.duration_ms)
                .unwrap()
                .len(),
            PREVIEW_WIDTH * PREVIEW_HEIGHT * 3
        );
        let out = dir.path().join("salida.mp4");
        let mut progress = Vec::new();
        tools
            .export(&source, &out, 1200, 2400, &info, |ms| progress.push(ms))
            .unwrap();
        assert!(!progress.is_empty());
        let cropped = tools.probe(&out).unwrap();
        assert!(
            (1100..=1300).contains(&cropped.duration_ms),
            "{:?}",
            cropped
        );
        let first = tools.frame(&out, 0, cropped.duration_ms).unwrap();
        assert!(first[pixel + 2] > first[pixel] + 100);
        let audio = command(&tools.ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "default=nw=1:nk=1",
            ])
            .arg(&out)
            .output()
            .unwrap();
        assert!(audio.status.success());
        assert_eq!(String::from_utf8_lossy(&audio.stdout).trim(), "aac");
        let decoded_audio = command(&tools.ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args([
                "-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(decoded_audio.status.success());
        assert!(decoded_audio.stdout.len() > 16000);
        assert!(
            decoded_audio
                .stdout
                .as_chunks::<2>()
                .0
                .iter()
                .any(|s| i16::from_le_bytes(*s).unsigned_abs() > 500)
        );
        let before = std::fs::read(&out).unwrap();
        assert!(tools.export(&source, &out, 0, 1000, &info, |_| {}).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), before);
        assert!(
            tools
                .export(&source, &source, 0, 1000, &info, |_| {})
                .is_err()
        );
    }
}
