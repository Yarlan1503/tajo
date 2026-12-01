use crate::media::MediaTools;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, TryRecvError},
};
use std::thread;
use std::time::{Duration, Instant};

pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;
const FPS: u64 = 24;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;

enum Message {
    Frame(u64, Vec<u8>),
    End(Result<(), String>),
}

pub struct Tick {
    pub position_ms: u64,
    pub frame: Option<Vec<u8>>,
    pub started: bool,
    pub finished: bool,
    pub error: Option<String>,
}

pub struct Playback {
    child: Arc<Mutex<Child>>,
    receiver: Option<Receiver<Message>>,
    pending: Option<(u64, Vec<u8>)>,
    start_ms: u64,
    duration_ms: u64,
    rate: f64,
    clock: Option<Instant>,
    last_index: Option<u64>,
    end: Option<Result<(), String>>,
}

impl Playback {
    pub fn start(
        tools: &MediaTools,
        path: &Path,
        start_ms: u64,
        duration_ms: u64,
        rate: f64,
    ) -> Result<Self, String> {
        if duration_ms == 0 || !rate.is_finite() || rate <= 0.0 {
            return Err("Duración o velocidad de reproducción inválida.".into());
        }
        let start_ms = start_ms.min(duration_ms.saturating_sub(1));
        let mut cmd = tools.decode_command(path, start_ms)?;
        cmd.args([
            "-map", "0:V:0", "-an", "-sn", "-dn", "-vf",
            "fps=24:start_time=0,scale=w='if(gte(dar,16/9),640,max(2,trunc(360*dar/2)*2))':h='if(gte(dar,16/9),max(2,trunc(640/dar/2)*2),360)',setsar=1,pad=640:360:(ow-iw)/2:(oh-ih)/2:black",
            "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
        ]).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo iniciar FFmpeg: {e}"))?;
        let stdout = child.stdout.take().expect("stdout configurado como pipe");
        let stderr = child.stderr.take().expect("stderr configurado como pipe");
        let child = Arc::new(Mutex::new(child));
        let worker_child = Arc::clone(&child);
        let (sender, receiver) = mpsc::sync_channel(3);
        let keep_runtime = tools.clone();
        thread::spawn(move || {
            let _runtime = keep_runtime;
            let error_reader = thread::spawn(move || {
                let mut reader = stderr;
                let mut saved = Vec::new();
                let mut buf = [0u8; 4096];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let keep = n.min(8192usize.saturating_sub(saved.len()));
                    saved.extend_from_slice(&buf[..keep]);
                }
                saved
            });
            let mut stdout = stdout;
            let mut index = 0u64;
            let mut read_error = None;
            loop {
                let mut frame = vec![0; FRAME_BYTES];
                let mut offset = 0;
                while offset < frame.len() {
                    match stdout.read(&mut frame[offset..]) {
                        Ok(0) => break,
                        Ok(n) => offset += n,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            read_error = Some(format!("Error leyendo video: {e}"));
                            break;
                        }
                    }
                }
                if offset != frame.len() {
                    if offset != 0 && read_error.is_none() {
                        read_error = Some("FFmpeg produjo un fotograma incompleto.".into());
                    }
                    break;
                }
                if sender.send(Message::Frame(index, frame)).is_err() {
                    break;
                }
                index = index.saturating_add(1);
            }
            drop(stdout);
            // Never hold the mutex while waiting: Drop can always terminate the process.
            let status = loop {
                let result = worker_child
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .try_wait();
                match result {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    Err(e) => break Err(e),
                }
            };
            let stderr = error_reader.join().unwrap_or_default();
            let result = match (read_error, status) {
                (Some(e), _) => Err(e),
                (_, Err(e)) => Err(format!("No se pudo esperar a FFmpeg: {e}")),
                (_, Ok(s)) if !s.success() => {
                    let detail = String::from_utf8_lossy(&stderr);
                    Err(format!("Falló FFmpeg: {}", detail.trim()))
                }
                _ if index == 0 => Err("FFmpeg no produjo fotogramas de video.".into()),
                _ => Ok(()),
            };
            let _ = sender.send(Message::End(result));
        });
        Ok(Self {
            child,
            receiver: Some(receiver),
            pending: None,
            start_ms,
            duration_ms,
            rate,
            clock: None,
            last_index: None,
            end: None,
        })
    }

    pub fn tick(&mut self) -> Tick {
        let mut frame = None;
        let mut started = false;
        let elapsed_ms = self
            .clock
            .map(|clock| (clock.elapsed().as_secs_f64() * self.rate * 1000.0) as u64)
            .unwrap_or(0);
        let span = self.duration_ms - self.start_ms;
        let frame_time = elapsed_ms.min(span - 1);
        let due = (frame_time as u128 * FPS as u128 / 1000) as u64;
        // Bound UI work even if the consumer was suspended for a long time.
        for _ in 0..32 {
            let message = if let Some((index, data)) = self.pending.take() {
                Message::Frame(index, data)
            } else {
                match self.receiver.as_ref().unwrap().try_recv() {
                    Ok(message) => message,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if self.end.is_none() {
                            self.end = Some(Err("Se interrumpió el decodificador.".into()));
                        }
                        break;
                    }
                }
            };
            match message {
                Message::Frame(index, data) if index <= due => {
                    if self.clock.is_none() {
                        self.clock = Some(Instant::now());
                        started = true;
                    }
                    self.last_index = Some(index);
                    frame = Some(data);
                }
                Message::Frame(index, data) => {
                    self.pending = Some((index, data));
                    break;
                }
                Message::End(result) => {
                    self.end = Some(result);
                    break;
                }
            }
        }
        let position_ms = self
            .start_ms
            .saturating_add(elapsed_ms)
            .min(self.duration_ms);
        let frame_end = self
            .last_index
            .map(|i| ((i as u128 + 1) * 1000 / FPS as u128).min(u64::MAX as u128) as u64)
            .unwrap_or(0);
        let finished = match &self.end {
            Some(Err(_)) => true,
            Some(Ok(())) => elapsed_ms >= frame_end || position_ms >= self.duration_ms,
            None => self.clock.is_some() && elapsed_ms >= span,
        };
        let error = self.end.as_ref().and_then(|r| r.as_ref().err().cloned());
        Tick {
            position_ms,
            frame,
            started,
            finished,
            error,
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        // Closing the receiver releases a producer blocked on the bounded channel.
        self.receiver.take();
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
        // The worker owns the reap and is deliberately not joined on the UI thread.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requiere ffmpeg y ffprobe"]
    fn invalid_input_reports_error_without_starting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no-es-video");
        std::fs::write(&path, b"not a video").unwrap();
        let tools = MediaTools::discover().unwrap();
        let mut playback = Playback::start(&tools, &path, 0, 1000, 1.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(Instant::now() < deadline);
            let tick = playback.tick();
            assert!(!tick.started);
            if tick.finished {
                assert!(tick.error.is_some());
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requiere ffmpeg y ffprobe"]
    fn real_playback_seek_rate_and_eof() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("video con espacios.mp4");
        let tools = MediaTools::discover().unwrap();
        let output = tools
            .fixture_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=red:s=160x90:r=24:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=160x90:r=24:d=1",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-c:v",
                "mpeg4",
                "-g",
                "48",
                "-y",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let info = tools.probe(&path).unwrap();
        assert!(!info.has_audio);
        assert!(Playback::start(&tools, &path, 0, 0, 1.0).is_err());
        assert!(Playback::start(&tools, &path, 0, info.duration_ms, f64::NAN).is_err());
        assert!(Playback::start(&tools, &path, 0, info.duration_ms, 0.0).is_err());
        let mut playback = Playback::start(&tools, &path, 1200, info.duration_ms, 2.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut first = None;
        let mut frames = 0;
        let elapsed = loop {
            assert!(Instant::now() < deadline, "sin EOF");
            let tick = playback.tick();
            assert!(tick.error.is_none(), "{:?}", tick.error);
            assert!(tick.position_ms >= 1200 && tick.position_ms <= info.duration_ms);
            if tick.started {
                assert!(first.is_none());
                first = Some(Instant::now());
            }
            if let Some(frame) = tick.frame {
                assert_eq!(frame.len(), FRAME_BYTES);
                let pixel = (HEIGHT / 2 * WIDTH + WIDTH / 2) * 3;
                assert!(frame[pixel + 2] > frame[pixel] + 100);
                frames += 1;
            }
            if tick.finished {
                break first.unwrap().elapsed();
            }
            thread::sleep(Duration::from_millis(4));
        };
        assert!(frames >= 8, "solo {frames} fotogramas");
        assert!(
            elapsed >= Duration::from_millis(300) && elapsed < Duration::from_millis(1000),
            "{elapsed:?}"
        );

        // The selected range ends before source EOF, on the red/blue boundary.
        let (start, end) = (500, 1000);
        let mut cut = Playback::start(&tools, &path, start, end, 2.0).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut red_frames = 0;
        loop {
            assert!(Instant::now() < deadline, "el corte no se detuvo");
            let tick = cut.tick();
            assert!(tick.error.is_none(), "{:?}", tick.error);
            assert!((start..=end).contains(&tick.position_ms));
            if let Some(frame) = tick.frame {
                let pixel = (HEIGHT / 2 * WIDTH + WIDTH / 2) * 3;
                assert!(
                    frame[pixel] > 200 && frame[pixel + 2] < 30,
                    "fotograma fuera del corte"
                );
                red_frames += 1;
            }
            if tick.finished {
                assert_eq!(tick.position_ms, end);
                break;
            }
            thread::sleep(Duration::from_millis(4));
        }
        assert!(red_frames >= 5, "solo {red_frames} fotogramas");
    }
}
