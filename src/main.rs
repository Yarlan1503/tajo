#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod brand;
mod controls;
mod dialog;
mod media;
mod os_open;
mod playback;
mod playback_audio;
mod theme;
mod timecode;
mod timeline;

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use controls::{Action, Speed};
use eframe::egui::{self, Color32, FontId, RichText, Stroke, pos2, vec2};
use media::{MediaInfo, MediaTools, PREVIEW_HEIGHT, PREVIEW_WIDTH};
use playback::Playback;
use playback_audio::AudioPlayback;
use theme::{ACCENT, BG, BORDER, HEAD, MATTE, MUTED, TEXT, WARNING};

const SEEK_INTERVAL: Duration = Duration::from_millis(65);

fn main() -> eframe::Result {
    let source = std::env::args_os().nth(1).map(PathBuf::from);
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("local.zazil.Tajo")
        .with_inner_size([960.0, 760.0])
        .with_min_inner_size([680.0, 590.0])
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(brand::ICON) {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Tajo",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Editor::new(&cc.egui_ctx, source)))),
    )
}

struct Video {
    id: u64,
    path: PathBuf,
    info: MediaInfo,
    cursor: u64,
    start: String,
    end: String,
    timeline: timeline::Timeline,
    segment_preview: Option<(u64, u64)>,
    preview: Option<egui::TextureHandle>,
    preview_time: Option<u64>,
    preview_error: Option<String>,
    last_request: Option<(u64, Instant)>,
}

impl Video {
    fn limits(&self) -> Result<(u64, u64), String> {
        let start = timecode::parse(&self.start).map_err(|e| format!("Inicio: {e}"))?;
        let end = timecode::parse(&self.end).map_err(|e| format!("Final: {e}"))?;
        if start >= end {
            return Err("El inicio debe estar antes del final.".into());
        }
        if end > self.info.duration_ms {
            return Err("El final no puede superar la duración del video.".into());
        }
        Ok((start, end))
    }

    fn playback_end(&self) -> u64 {
        self.segment_preview
            .map_or(self.info.duration_ms, |(_, end)| end)
    }

    fn seek(&mut self, position: u64) {
        self.cursor = position.min(self.info.duration_ms);
        self.timeline.reveal(self.cursor, self.info.duration_ms);
        self.leave_segment_if_outside();
    }

    fn leave_segment_if_outside(&mut self) {
        if self
            .segment_preview
            .is_some_and(|(start, end)| !(start..=end).contains(&self.cursor))
        {
            self.segment_preview = None;
        }
    }

    fn show_frame(&mut self, ctx: &egui::Context, time: u64, size: [usize; 2], rgb: &[u8]) {
        let image = egui::ColorImage::from_rgb(size, rgb);
        if let Some(texture) = &mut self.preview {
            texture.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.preview =
                Some(ctx.load_texture("previsualización", image, egui::TextureOptions::LINEAR));
        }
        self.preview_time = Some(time);
        self.preview_error = None;
    }
}

struct FrameRequest {
    tools: MediaTools,
    path: PathBuf,
    id: u64,
    position: u64,
    duration: u64,
}

enum Event {
    Picked {
        save: bool,
        result: Result<Option<PathBuf>, String>,
    },
    Loaded {
        id: u64,
        path: PathBuf,
        result: Result<MediaInfo, String>,
    },
    Frame {
        id: u64,
        time: u64,
        result: Result<Vec<u8>, String>,
    },
    ExportProgress(u64, u64),
    Exported(u64, Result<PathBuf, String>),
}

#[derive(Clone)]
struct Events {
    sender: Sender<Event>,
    ctx: egui::Context,
}

impl Events {
    fn send(&self, message: Event) {
        if self.sender.send(message).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

struct Playing {
    stream: Playback,
    audio: Option<AudioPlayback>,
    buffering_since: Instant,
}

struct Editor {
    brand: brand::Brand,
    tools: Result<MediaTools, String>,
    video: Option<Video>,
    playing: Option<Playing>,
    speed: Speed,
    resume_after_scrub: bool,
    next_id: u64,
    dialog_open: bool,
    #[cfg(windows)]
    save_path: Option<String>,
    loading: bool,
    export: Option<(u64, u64)>,
    saved_fragment: Option<PathBuf>,
    export_generation: u64,
    open_tasks: Vec<(u64, std::thread::JoinHandle<std::io::Result<()>>)>,
    notice: Option<(String, bool)>,
    events: Events,
    inbox: Receiver<Event>,
    frames: Sender<FrameRequest>,
}

impl Editor {
    fn new(ctx: &egui::Context, source: Option<PathBuf>) -> Self {
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_visuals(theme::visuals());
        ctx.style_mut(|style| {
            style.spacing.item_spacing = vec2(10.0, 8.0);
            style.spacing.button_padding = vec2(12.0, 6.0);
        });

        let (sender, inbox) = mpsc::channel();
        let events = Events {
            sender,
            ctx: ctx.clone(),
        };
        let (frames, requests) = mpsc::channel::<FrameRequest>();
        let frame_events = events.clone();
        thread::spawn(move || {
            while let Ok(first) = requests.recv() {
                // Finish the current decode, but skip obsolete queued positions.
                let job = requests.try_iter().last().unwrap_or(first);
                let result = job.tools.frame(&job.path, job.position, job.duration);
                frame_events.send(Event::Frame {
                    id: job.id,
                    time: job.position,
                    result,
                });
            }
        });

        let mut app = Self {
            brand: brand::Brand::new(ctx),
            tools: MediaTools::discover(),
            video: None,
            playing: None,
            speed: Speed::default(),
            resume_after_scrub: false,
            next_id: 0,
            dialog_open: false,
            #[cfg(windows)]
            save_path: None,
            loading: false,
            export: None,
            saved_fragment: None,
            export_generation: 0,
            open_tasks: Vec::new(),
            notice: None,
            events,
            inbox,
            frames,
        };
        if let Some(path) = source {
            app.load(path);
        }
        app
    }

    fn busy(&self) -> bool {
        let busy = self.dialog_open || self.loading || self.export.is_some();
        #[cfg(windows)]
        let busy = busy || self.save_path.is_some();
        busy
    }

    fn load(&mut self, path: PathBuf) {
        let Ok(tools) = self.tools.clone() else {
            return;
        };
        self.invalidate_saved();
        self.resume_after_scrub = false;
        self.pause();
        self.loading = true;
        self.notice = None;
        self.next_id += 1;
        let id = self.next_id;
        let events = self.events.clone();
        thread::spawn(move || {
            // Ensure a user-supplied relative path isn't read as an FFmpeg protocol.
            let result = std::path::absolute(&path)
                .map_err(|e| format!("No se pudo resolver la ruta: {e}"))
                .and_then(|absolute| tools.probe(&absolute).map(|info| (absolute, info)));
            let (path, result) = match result {
                Ok((absolute, info)) => (absolute, Ok(info)),
                Err(error) => (path, Err(error)),
            };
            events.send(Event::Loaded { id, path, result });
        });
    }

    fn select_file(&mut self, request: dialog::Pick) {
        self.resume_after_scrub = false;
        self.pause();
        self.dialog_open = true;
        let save = matches!(request, dialog::Pick::Save { .. });
        let events = self.events.clone();
        thread::spawn(move || {
            events.send(Event::Picked {
                save,
                result: dialog::pick(request),
            })
        });
    }

    fn select_destination(&mut self) {
        self.invalidate_saved();
        self.resume_after_scrub = false;
        self.pause();
        #[cfg(windows)]
        if let Some((folder, name)) = self.suggested_destination() {
            self.save_path = Some(folder.join(name).to_string_lossy().into_owned());
        }
        #[cfg(not(windows))]
        self.browse_destination();
    }

    fn suggested_destination(&self) -> Option<(PathBuf, String)> {
        let video = self.video.as_ref()?;
        let name = video.path.file_stem().unwrap_or_default().to_string_lossy();
        let folder = video.path.parent().unwrap_or(Path::new(".")).to_path_buf();
        Some((folder, format!("{name}-corte.mp4")))
    }

    fn browse_destination(&mut self) {
        if let Some((folder, name)) = self.suggested_destination() {
            self.select_file(dialog::Pick::Save { folder, name });
        }
    }

    #[cfg(windows)]
    fn show_save_path(&mut self, ctx: &egui::Context) {
        let Some(mut path) = self.save_path.take() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("ruta de salida")).show(ctx, |ui| {
            ui.heading("Guardar MP4");
            ui.label(RichText::new("Carpeta y nombre del archivo nuevo").color(MUTED));
            let width = (ctx.content_rect().width() - 70.0).min(530.0);
            ui.add(
                egui::TextEdit::singleline(&mut path)
                    .desired_width(width)
                    .font(egui::TextStyle::Monospace),
            );
            ui.horizontal(|ui| {
                let browse = ui.button("Examinar…").clicked();
                let (save, cancel) = ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save = ui
                            .add_enabled(
                                !path.trim().is_empty(),
                                egui::Button::new(RichText::new("Guardar").strong().color(BG))
                                    .fill(ACCENT),
                            )
                            .clicked();
                        (save, ui.button("Cancelar").clicked())
                    })
                    .inner;
                (save, cancel, browse)
            })
            .inner
        });
        let (save, cancel, browse) = modal.inner;
        if save {
            self.export_to(PathBuf::from(path));
        } else if browse {
            self.browse_destination();
        } else if !cancel && !modal.should_close() {
            self.save_path = Some(path);
        }
    }

    fn export_to(&mut self, mut target: PathBuf) {
        self.invalidate_saved();
        let (Some(video), Ok(tools)) = (&self.video, self.tools.clone()) else {
            return;
        };
        let Ok((start, end)) = video.limits() else {
            return;
        };
        if !target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        {
            target.as_mut_os_string().push(".mp4");
        }
        let source = video.path.clone();
        let info = video.info.clone();
        self.notice = None;
        self.export = Some((0, end - start));
        let generation = self.export_generation;
        let events = self.events.clone();
        thread::spawn(move || {
            let result = tools.export(&source, &target, start, end, &info, |ms| {
                events.send(Event::ExportProgress(generation, ms));
            });
            events.send(Event::Exported(generation, result.map(|()| target)));
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let mut pending = Vec::new();
        for (generation, task) in self.open_tasks.drain(..) {
            if task.is_finished() {
                let result = task.join().unwrap_or_else(|_| {
                    Err(std::io::Error::other(
                        "El hilo de apertura terminó inesperadamente",
                    ))
                });
                if generation == self.export_generation
                    && let Err(error) = result
                {
                    self.notice = Some((format!("No se pudo abrir: {error}"), true));
                }
            } else {
                pending.push((generation, task));
            }
        }
        self.open_tasks = pending;
        if !self.open_tasks.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        while let Ok(event) = self.inbox.try_recv() {
            match event {
                Event::Picked { save, result } => {
                    self.dialog_open = false;
                    match result {
                        Ok(Some(path)) if save => self.export_to(path),
                        Ok(Some(path)) => self.load(path),
                        Ok(None) => (),
                        Err(error) => self.notice = Some((error, true)),
                    }
                }
                Event::Loaded { id, path, result } => {
                    self.loading = false;
                    match result {
                        Ok(info) => {
                            self.video = Some(Video {
                                id,
                                path,
                                cursor: 0,
                                start: timecode::format(0),
                                end: timecode::format(info.duration_ms),
                                timeline: timeline::Timeline::default(),
                                segment_preview: None,
                                info,
                                preview: None,
                                preview_time: None,
                                preview_error: None,
                                last_request: None,
                            });
                        }
                        Err(error) => self.notice = Some((error, true)),
                    }
                }
                Event::Frame { id, time, result } => {
                    if let Some(video) = &mut self.video
                        && video.id == id
                        && self.playing.is_none()
                    {
                        match result {
                            Ok(bytes)
                                if time == video.cursor
                                    && bytes.len() == PREVIEW_WIDTH * PREVIEW_HEIGHT * 3 =>
                            {
                                video.show_frame(
                                    ctx,
                                    time,
                                    [PREVIEW_WIDTH, PREVIEW_HEIGHT],
                                    &bytes,
                                );
                            }
                            other
                                if time == video.cursor
                                    && video
                                        .last_request
                                        .is_some_and(|(asked, _)| asked == time) =>
                            {
                                video.preview_error = Some(other.err().unwrap_or_else(|| {
                                    "El fotograma devuelto no es válido.".into()
                                }));
                            }
                            _ => (),
                        }
                    }
                }
                Event::ExportProgress(generation, ms) => {
                    if generation == self.export_generation
                        && let Some((current, total)) = &mut self.export
                    {
                        *current = (*current).max(ms.min(*total));
                    }
                }
                Event::Exported(generation, result) if generation == self.export_generation => {
                    self.export = None;
                    match result {
                        Ok(path) => {
                            self.saved_fragment = Some(path);
                            self.brand.exported(ctx);
                            self.notice = None;
                        }
                        Err(error) => {
                            self.saved_fragment = None;
                            self.notice = Some((error, true));
                        }
                    }
                }
                Event::Exported(..) => (),
            }
        }
    }

    fn invalidate_saved(&mut self) {
        self.saved_fragment = None;
        self.export_generation = self.export_generation.wrapping_add(1);
    }

    fn open_saved(&mut self, action: controls::SavedFragmentAction) {
        let Some(path) = self.saved_fragment.as_ref() else {
            return;
        };
        let task = match action {
            controls::SavedFragmentAction::ViewVideo => os_open::open_file(path),
            controls::SavedFragmentAction::OpenFolder => os_open::open_folder(
                path.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            ),
        };
        match task {
            Ok(task) => self.open_tasks.push((self.export_generation, task)),
            Err(error) => self.notice = Some((format!("No se pudo abrir: {error}"), true)),
        }
    }

    fn play(&mut self) {
        let (Some(video), Ok(tools)) = (&mut self.video, &self.tools) else {
            return;
        };
        let duration = video.playback_end();
        if video.cursor >= duration {
            return;
        }
        let rate = self.speed.rate();
        match Playback::start(tools, &video.path, video.cursor, duration, rate) {
            Ok(stream) => {
                self.notice = None;
                video.last_request = None;
                video.preview_error = None;
                let audio = if video.info.has_audio {
                    let max_source_ms = video.segment_preview.map(|(_, end)| end - video.cursor);
                    match AudioPlayback::start(
                        tools,
                        &video.path,
                        video.cursor,
                        rate,
                        max_source_ms,
                    ) {
                        Ok(audio) => Some(audio),
                        Err(error) => {
                            self.notice = Some((format!("Reproducción sin audio: {error}"), true));
                            None
                        }
                    }
                } else {
                    None
                };
                self.playing = Some(Playing {
                    stream,
                    audio,
                    buffering_since: Instant::now(),
                });
            }
            Err(error) => self.notice = Some((error, true)),
        }
    }

    fn pause(&mut self) {
        if self.playing.take().is_some()
            && let Some(video) = &mut self.video
        {
            video.last_request = None;
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let (Some(play), Some(video)) = (&mut self.playing, &mut self.video) else {
            return;
        };
        if let Some(error) = play.audio.as_mut().and_then(AudioPlayback::take_error) {
            self.notice = Some((format!("Reproducción sin audio: {error}"), true));
            play.audio = None;
        }
        // Briefly prebuffer the audio before the video clock starts. A slow or
        // unavailable device must never prevent the picture from playing.
        if play.buffering_since.elapsed() < Duration::from_millis(250)
            && play.audio.as_ref().is_some_and(|audio| !audio.is_ready())
        {
            return;
        }
        let tick = play.stream.tick();
        video.cursor = tick.position_ms.min(video.playback_end());
        video
            .timeline
            .follow_playback(video.cursor, video.info.duration_ms);
        if tick.started
            && let Some(audio) = &play.audio
        {
            audio.begin();
        }
        if let Some(rgb) = tick.frame {
            video.show_frame(ctx, video.cursor, [playback::WIDTH, playback::HEIGHT], &rgb);
        }
        if let Some(error) = tick.error {
            self.notice = Some((error, true));
            self.pause();
        } else if tick.finished {
            video.cursor = video.playback_end();
            // Keep the last in-range image rather than seek to a frame after the cut.
            let keep_frame = video.segment_preview.is_some() && video.preview.is_some();
            let cursor = video.cursor;
            self.pause();
            if keep_frame && let Some(video) = &mut self.video {
                video.last_request = Some((cursor, Instant::now()));
                video.preview_time = Some(cursor);
            }
        }
    }

    fn transport(&mut self, action: Action) {
        let restart = if action == Action::Restart {
            let Some(video) = &self.video else { return };
            let Ok(limits) = video.limits() else { return };
            Some(limits)
        } else {
            None
        };
        self.resume_after_scrub = false;
        let was_playing = self.playing.is_some();
        self.pause();
        let Some(video) = &mut self.video else { return };
        let duration = video.info.duration_ms;
        let resume = match action {
            Action::Toggle => {
                if !was_playing && video.cursor >= video.playback_end() {
                    video.cursor = video.segment_preview.map_or(0, |(start, _)| start);
                }
                if !was_playing {
                    video.timeline.reveal(video.cursor, duration);
                }
                !was_playing
            }
            Action::Restart => {
                if let Some((start, end)) = restart {
                    video.segment_preview = Some((start, end));
                    video.seek(start);
                    video.last_request = None;
                }
                true
            }
            Action::Back | Action::Forward => {
                video.seek(controls::jump(
                    video.cursor,
                    action == Action::Forward,
                    duration,
                ));
                was_playing
            }
            Action::Speed(speed) => {
                self.speed = speed;
                was_playing
            }
        };
        if resume {
            self.play();
        }
    }

    fn request_frame(&mut self, ctx: &egui::Context, dragging: bool) {
        let (Some(video), Ok(tools)) = (&mut self.video, &self.tools) else {
            return;
        };
        let now = Instant::now();
        if let Some((last, when)) = video.last_request {
            if last == video.cursor {
                return;
            }
            let elapsed = now.duration_since(when);
            if dragging && elapsed < SEEK_INTERVAL {
                ctx.request_repaint_after(SEEK_INTERVAL - elapsed);
                return;
            }
        }
        video.last_request = Some((video.cursor, now));
        video.preview_error = None;
        let _ = self.frames.send(FrameRequest {
            tools: tools.clone(),
            path: video.path.clone(),
            id: video.id,
            position: video.cursor,
            duration: video.info.duration_ms,
        });
    }
}

impl eframe::App for Editor {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        self.tick(ctx);
        if self.export.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if !self.busy()
            && self.tools.is_ok()
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()))
        {
            self.load(path);
        }
        let mut timeline = timeline::Input::default();
        let mut endpoints: [controls::TimeEdit; 2] = Default::default();
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(26))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    self.brand.header(ui);
                    ui.label(RichText::new("Tajo").size(32.0).strong());
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("RECORTE DE VIDEO")
                            .size(11.0)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let open = ui.add_enabled(
                            !self.busy() && self.tools.is_ok(),
                            egui::Button::new("Abrir video"),
                        );
                        if open.clicked()
                            || (open.enabled()
                                && ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)
                                }))
                        {
                            self.select_file(dialog::Pick::Open);
                        }
                    });
                });

                ui.add_space(7.0);
                if let Some(video) = &self.video {
                    ui.add(
                        egui::Label::new(RichText::new(file_name(&video.path)).color(MUTED))
                            .truncate(),
                    )
                    .on_hover_text(video.path.display().to_string());
                } else {
                    ui.label(RichText::new("El original no se modifica.").color(MUTED));
                }
                ui.add_space(4.0);
                let reserve = if self.video.is_some() {
                    if self.saved_fragment.is_some() {
                        335.0
                    } else {
                        269.0
                    }
                } else {
                    55.0
                };
                let preview_height = (ui.available_height() - reserve).max(132.0);
                let dragging_file = !self.busy() && ui.input(|i| !i.raw.hovered_files.is_empty());
                let empty_clicked = preview(
                    ui,
                    self.video.as_ref(),
                    preview_height,
                    self.loading,
                    dragging_file,
                    &mut self.brand,
                );
                if empty_clicked && !self.busy() && self.tools.is_ok() {
                    self.select_file(dialog::Pick::Open);
                }

                if let Err(error) = &self.tools {
                    let retry = ui.button("Reintentar").clicked();
                    ui.add(egui::Label::new(RichText::new(error).color(WARNING)).truncate())
                        .on_hover_text(error);
                    if retry {
                        self.tools = MediaTools::discover();
                    }
                    return;
                }

                let enable_edit = !self.busy();
                if let Some(video) = &mut self.video {
                    let playing = self.playing.is_some();
                    ui.add_enabled_ui(enable_edit, |ui| {
                        action = controls::transport(
                            ui,
                            playing,
                            self.speed,
                            video.cursor,
                            video.info.duration_ms,
                            video.limits().ok().map(|(start, _)| start),
                        );
                    });
                    timeline = draw_timeline(ui, video, playing, enable_edit);
                    ui.add_space(6.0);
                    ui.add_enabled_ui(enable_edit, |ui| {
                        ui.columns(2, |columns| {
                            let duration = video.info.duration_ms;
                            endpoints[0] = controls::time_field(
                                &mut columns[0],
                                "Inicio",
                                &mut video.start,
                                video.cursor,
                                duration,
                            );
                            endpoints[1] = controls::time_field(
                                &mut columns[1],
                                "Final",
                                &mut video.end,
                                video.cursor,
                                duration,
                            );
                        });
                    });
                    ui.add_space(8.0);
                    let limits = video.limits();
                    let mut save = false;
                    ui.horizontal(|ui| {
                        let status = ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if let Some((progress, total)) = self.export {
                                    ui.add(
                                        egui::ProgressBar::new(
                                            (progress as f64 / total as f64) as f32,
                                        )
                                        .text("Exportando…")
                                        .desired_width(210.0),
                                    );
                                } else {
                                    save = controls::save_fragment_button(
                                        ui,
                                        limits.is_ok() && enable_edit,
                                    );
                                }
                                match &limits {
                                    Ok((start, end)) => {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("Duración del corte")
                                                        .color(MUTED),
                                                );
                                                ui.label(
                                                    RichText::new(timecode::format(end - start))
                                                        .monospace(),
                                                );
                                            },
                                        );
                                    }
                                    Err(error) => {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(error).color(WARNING),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(error);
                                            },
                                        );
                                    }
                                }
                            },
                        );
                        status
                            .response
                            .on_hover_text("El recorte se guarda como un archivo nuevo.");
                    });
                    if save {
                        self.select_destination();
                    }
                }
                if let Some(path) = &self.saved_fragment
                    && let Some(saved_action) = controls::saved_fragment(ui, path, &self.brand)
                {
                    self.open_saved(saved_action);
                }
                if let Some((message, is_error)) = &self.notice {
                    let line = message.lines().next().unwrap_or_default();
                    ui.add(
                        egui::Label::new(RichText::new(line).size(13.0).color(if *is_error {
                            WARNING
                        } else {
                            ACCENT
                        }))
                        .truncate(),
                    )
                    .on_hover_text(message);
                }
            });
        #[cfg(windows)]
        self.show_save_path(ctx);
        if let Some(video) = &mut self.video
            && let Some(segment) = video.segment_preview
            && video.limits().ok() != Some(segment)
        {
            video.segment_preview = None;
            self.pause();
        }
        if let Some(action) = action {
            self.transport(action);
        } else if !self.busy() {
            let field_seek = endpoints.iter().find_map(|edit| edit.position);
            let key_seek = if !endpoints.iter().any(|edit| edit.focused)
                && !egui::Popup::is_any_open(ctx)
                && let Some(video) = &self.video
            {
                controls::keyboard_seek(ctx, video.cursor, video.info.duration_ms)
            } else {
                None
            };
            if let Some((endpoint, position)) = timeline.trim {
                self.resume_after_scrub = false;
                self.pause();
                if let Some(video) = &mut self.video {
                    match endpoint {
                        timeline::Endpoint::Start => video.start = timecode::format(position),
                        timeline::Endpoint::End => video.end = timecode::format(position),
                    }
                    video.segment_preview = None;
                    video.seek(position);
                    ctx.request_repaint();
                }
            } else if let Some(position) = field_seek.or(key_seek) {
                self.resume_after_scrub = false;
                self.pause();
                if let Some(video) = &mut self.video {
                    video.seek(position);
                    ctx.request_repaint();
                }
            } else if let Some(position) = timeline.seek {
                if let Some(video) = &mut self.video {
                    video.seek(position);
                }
                if self.playing.is_some() {
                    self.pause();
                    self.resume_after_scrub = true;
                }
            }
            if !timeline.held && std::mem::take(&mut self.resume_after_scrub) {
                self.play();
            }
        }
        if self.playing.is_none() {
            let repeating = timeline.held
                || endpoints.iter().any(|edit| edit.held)
                || ctx.input(|i| {
                    [
                        egui::Key::ArrowLeft,
                        egui::Key::ArrowRight,
                        egui::Key::ArrowUp,
                        egui::Key::ArrowDown,
                    ]
                    .into_iter()
                    .any(|key| i.key_down(key))
                });
            self.request_frame(ctx, repeating);
        } else {
            ctx.request_repaint_after(Duration::from_millis(12));
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn preview(
    ui: &mut egui::Ui,
    video: Option<&Video>,
    height: f32,
    loading: bool,
    dropping: bool,
    brand: &mut brand::Brand,
) -> bool {
    let sense = if video.is_some() {
        egui::Sense::hover()
    } else {
        egui::Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    let painter = ui.painter_at(rect);
    let fill = if video.is_none() && !loading {
        theme::WELCOME_BG
    } else {
        MATTE
    };
    painter.rect_filled(rect, 8.0, fill);
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0_f32, if dropping { ACCENT } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    if let Some(texture) = video.and_then(|v| v.preview.as_ref()) {
        let ratio = PREVIEW_WIDTH as f32 / PREVIEW_HEIGHT as f32;
        let h = (height - 4.0).min((rect.width() - 4.0) / ratio);
        let image_rect = egui::Rect::from_center_size(rect.center(), vec2(h * ratio, h));
        painter.image(
            texture.id(),
            image_rect,
            egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    let top = rect.center() - vec2(0.0, 11.0);
    if dropping {
        painter.rect_filled(
            egui::Rect::from_center_size(top, vec2(260.0, 40.0)),
            6.0,
            BG,
        );
        painter.text(
            top,
            egui::Align2::CENTER_CENTER,
            "Suelta para abrir el video",
            FontId::proportional(18.0),
            ACCENT,
        );
    } else if let Some(error) = video.and_then(|v| v.preview_error.as_deref()) {
        painter.rect_filled(
            egui::Rect::from_center_size(top, vec2(260.0, 40.0)),
            6.0,
            BG,
        );
        painter.text(
            top,
            egui::Align2::CENTER_CENTER,
            "No se pudo mostrar el fotograma",
            FontId::proportional(16.0),
            WARNING,
        );
        response.clone().on_hover_text(error);
    } else if loading || video.is_some_and(|v| v.preview.is_none()) {
        painter.rect_filled(
            egui::Rect::from_center_size(top, vec2(230.0, 40.0)),
            6.0,
            BG,
        );
        painter.text(
            top,
            egui::Align2::CENTER_CENTER,
            if loading {
                "Abriendo video…"
            } else {
                "Preparando fotograma…"
            },
            FontId::proportional(17.0),
            MUTED,
        );
    } else if video.is_none() {
        let half_art = brand.welcome(ui.ctx(), &painter, rect);
        let top = if half_art > 0.0 {
            rect.center() + vec2(0.0, half_art - 16.0)
        } else {
            top
        };
        painter.text(
            top,
            egui::Align2::CENTER_CENTER,
            "Abre o arrastra un video",
            FontId::proportional(23.0),
            TEXT,
        );
        painter.text(
            top + vec2(0.0, 32.0),
            egui::Align2::CENTER_CENTER,
            "Elige un fragmento y guárdalo como MP4",
            FontId::proportional(14.0),
            MUTED,
        );
    }
    response.clicked()
}

fn draw_timeline(
    ui: &mut egui::Ui,
    video: &mut Video,
    playing: bool,
    enabled: bool,
) -> timeline::Input {
    let duration = video.info.duration_ms;
    let cursor = video.cursor;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(timecode::format(cursor))
                .size(17.0)
                .monospace()
                .color(HEAD),
        );
        ui.label(
            RichText::new(format!("/ {}", timecode::format(duration)))
                .monospace()
                .color(MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                video.timeline.zoom_controls(ui, cursor, duration)
            });
            ui.add_space(5.0);
            let label = if video.segment_preview.is_some() {
                if playing {
                    "Reproduciendo el corte".into()
                } else {
                    "Vista previa del corte".into()
                }
            } else if playing {
                "Reproduciendo".into()
            } else if let Some(time) = video.preview_time.filter(|t| *t != cursor) {
                format!("Fotograma {}", timecode::format(time))
            } else {
                "Flechas para explorar".into()
            };
            ui.add(egui::Label::new(RichText::new(label).size(12.0).color(MUTED)).truncate());
        });
    });
    let limits = video.limits().ok();
    video.timeline.draw(ui, cursor, duration, limits, enabled)
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn export_result_is_invalidated_and_old_events_cannot_restore_it() {
        let ctx = egui::Context::default();
        let mut editor = Editor::new(&ctx, None);
        let path = PathBuf::from("vídeo & corte.mp4");
        editor.export = Some((0, 100));
        editor
            .events
            .send(Event::Exported(editor.export_generation, Ok(path.clone())));
        editor.receive(&ctx);
        assert_eq!(editor.saved_fragment.as_ref(), Some(&path));
        let old = editor.export_generation;
        editor.invalidate_saved();
        editor.export = Some((0, 100));
        editor.events.send(Event::ExportProgress(old, 90));
        editor.events.send(Event::Exported(old, Ok(path)));
        editor.receive(&ctx);
        assert_eq!(editor.export, Some((0, 100)));
        assert!(editor.saved_fragment.is_none());
        editor.events.send(Event::Exported(
            editor.export_generation,
            Err("error de prueba".into()),
        ));
        editor.receive(&ctx);
        assert!(editor.export.is_none());
        assert!(editor.saved_fragment.is_none());
        assert_eq!(
            editor.notice.as_ref().map(|n| n.0.as_str()),
            Some("error de prueba")
        );
    }
}
