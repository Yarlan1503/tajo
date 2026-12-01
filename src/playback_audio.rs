use crate::media::MediaTools;
use rodio::{OutputStreamBuilder, Sink, buffer::SamplesBuffer};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread;
use std::time::Duration;

const CHANNELS: u16 = 2;
const SAMPLE_RATE: u32 = 48_000;
// 50 ms por bloque; como máximo ~300 ms entre canal y Sink.
const CHUNK_BYTES: usize = 4800 * 4;
const MAX_SINK_CHUNKS: usize = 4;

pub struct AudioPlayback {
    stopped: Arc<AtomicBool>,
    begun: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    errors: Receiver<String>,
}

impl AudioPlayback {
    pub fn start(
        tools: &MediaTools,
        path: &Path,
        start_ms: u64,
        rate: f64,
        max_source_ms: Option<u64>,
    ) -> Result<Self, String> {
        if !rate.is_finite() || !(0.5..=2.0).contains(&rate) {
            return Err("La velocidad de audio no es válida.".into());
        }
        let mut command = tools.decode_command(path, start_ms)?;
        let mut filter = "aresample=48000:async=1:first_pts=0".to_owned();
        if let Some(duration) = max_source_ms {
            filter.push_str(&format!(
                ",atrim=duration={}",
                crate::media::seconds(duration)
            ));
        }
        filter.push_str(&format!(",atempo={rate}"));
        command
            .args([
                "-map",
                "0:a:0",
                "-vn",
                "-af",
                &filter,
                "-ac",
                "2",
                "-ar",
                "48000",
                "-c:a",
                "pcm_f32le",
                "-f",
                "f32le",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let stopped = Arc::new(AtomicBool::new(false));
        let begun = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let (errors_tx, errors) = mpsc::channel();
        let stop = Arc::clone(&stopped);
        let begin = Arc::clone(&begun);
        let buffered = Arc::clone(&ready);
        let keep_runtime = tools.clone();
        thread::Builder::new()
            .name("audio-reproduccion".into())
            .spawn(move || {
                let _runtime = keep_runtime;
                if let Err(error) = play(command, &stop, &begin, &buffered)
                    && !stop.load(Ordering::Acquire)
                {
                    let _ = errors_tx.send(error);
                }
            })
            .map_err(|e| format!("No se pudo iniciar el audio: {e}"))?;
        Ok(Self {
            stopped,
            begun,
            ready,
            errors,
        })
    }

    pub fn begin(&self) {
        self.begun.store(true, Ordering::Release);
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}

impl Drop for AudioPlayback {
    fn drop(&mut self) {
        // The worker drops the output and reaps FFmpeg; do not wait on the UI.
        self.stopped.store(true, Ordering::Release);
    }
}

enum Decoded {
    Samples(Vec<f32>),
    Eof,
    Error(String),
}

fn send_decoded(tx: &SyncSender<Decoded>, stop: &AtomicBool, mut item: Decoded) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        match tx.try_send(item) {
            Ok(()) => return true,
            Err(TrySendError::Full(value)) => {
                item = value;
                thread::sleep(Duration::from_millis(5));
            }
            Err(TrySendError::Disconnected(_)) => return false,
        }
    }
}

fn read_pcm(mut stdout: impl Read, tx: SyncSender<Decoded>, stop: Arc<AtomicBool>) {
    let mut bytes = vec![0u8; CHUNK_BYTES];
    let mut used = 0;
    loop {
        match stdout.read(&mut bytes[used..]) {
            Ok(0) => {
                if used % 8 != 0 {
                    let _ =
                        send_decoded(&tx, &stop, Decoded::Error("Audio PCM incompleto.".into()));
                } else if used > 0 {
                    let samples = pcm_samples(&bytes[..used]);
                    if !send_decoded(&tx, &stop, Decoded::Samples(samples)) {
                        return;
                    }
                }
                let _ = send_decoded(&tx, &stop, Decoded::Eof);
                return;
            }
            Ok(n) => {
                used += n;
                if used == bytes.len() {
                    if !send_decoded(&tx, &stop, Decoded::Samples(pcm_samples(&bytes))) {
                        return;
                    }
                    used = 0;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = send_decoded(
                    &tx,
                    &stop,
                    Decoded::Error(format!("Error al leer el audio: {e}")),
                );
                return;
            }
        }
    }
}

fn pcm_samples(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| {
            let sample = f32::from_le_bytes(*b);
            if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        })
        .collect()
}

fn play(
    mut command: Command,
    stop: &Arc<AtomicBool>,
    begin: &AtomicBool,
    ready: &AtomicBool,
) -> Result<(), String> {
    let stream = OutputStreamBuilder::open_default_stream()
        .map_err(|e| format!("No se pudo abrir el dispositivo de audio: {e}"))?;
    let sink = Sink::connect_new(stream.mixer());
    sink.pause();
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("No se pudo iniciar ffmpeg para audio: {e}"))?;
    let stdout = child.stdout.take().expect("stdout configurado como pipe");
    let (tx, rx) = mpsc::sync_channel(2);
    let reader_stop = Arc::clone(stop);
    let reader = match thread::Builder::new()
        .name("audio-decodificacion".into())
        .spawn(move || read_pcm(stdout, tx, reader_stop))
    {
        Ok(reader) => reader,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("No se pudo iniciar el lector de audio: {e}"));
        }
    };
    let mut eof = false;
    let mut playing = false;
    let mut result = Ok(());
    while !stop.load(Ordering::Acquire) {
        if !playing && begin.load(Ordering::Acquire) {
            sink.play();
            playing = true;
        }
        if !eof && sink.len() < MAX_SINK_CHUNKS {
            match rx.try_recv() {
                Ok(Decoded::Samples(samples)) => {
                    sink.append(SamplesBuffer::new(CHANNELS, SAMPLE_RATE, samples));
                    if sink.len() >= 2 {
                        ready.store(true, Ordering::Release);
                    }
                }
                Ok(Decoded::Eof) => {
                    ready.store(true, Ordering::Release);
                    eof = true;
                }
                Ok(Decoded::Error(error)) => {
                    result = Err(error);
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    result = Err("Se interrumpió el lector de audio.".into());
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if eof {
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => {
                    result = Err(
                        "FFmpeg no pudo decodificar el audio (quizá el archivo no contiene audio)."
                            .into(),
                    );
                    break;
                }
                Ok(Some(_)) if sink.empty() => break,
                Err(e) => {
                    result = Err(format!("No se pudo esperar a ffmpeg: {e}"));
                    break;
                }
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    sink.stop();
    // Cerrar el canal desbloquea al lector; matar el proceso libera su lectura de pipe.
    drop(rx);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_clamps_and_sanitizes() {
        let input = [2.0f32, -3.0, f32::NAN, 0.25]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(pcm_samples(&input), vec![1.0, -1.0, 0.0, 0.25]);
    }
    #[test]
    fn reader_handles_short_reads_and_partial_frames() {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(2);
        read_pcm(&[0u8; 7][..], tx, stop);
        assert!(matches!(rx.recv().unwrap(), Decoded::Error(_)));
    }
}
