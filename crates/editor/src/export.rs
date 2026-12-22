//! Renders the timeline to an MP4: each frame is the video under it (fit
//! and centered on black) with its captions drawn on top, and the sound is
//! the video track's audio, as playback hears it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use media::{EncodeSettings, Encoder};

use crate::mixer::TrackAudio;
use crate::caption_render::CaptionPainter;
use crate::captions::CaptionTrack;
use crate::render::Decoders;
use crate::video_track::VideoTrack;

const SAMPLE_RATE: u32 = 48_000;
const AUDIO_BIT_RATE: f64 = 192_000.0;

/// Output height (or width, for portrait) of an export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// The project's own frame size.
    Source,
    P720,
    P1080,
    P1440,
    P2160,
}

impl Resolution {
    pub const ALL: [Self; 5] = [Self::P720, Self::P1080, Self::P1440, Self::P2160, Self::Source];

    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "Same as video",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "2K",
            Self::P2160 => "4K",
        }
    }

    fn short_side(self) -> Option<u32> {
        match self {
            Self::Source => None,
            Self::P720 => Some(720),
            Self::P1080 => Some(1080),
            Self::P1440 => Some(1440),
            Self::P2160 => Some(2160),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportQuality {
    Smaller,
    Recommended,
    Higher,
}

impl ExportQuality {
    pub const ALL: [Self; 3] = [Self::Smaller, Self::Recommended, Self::Higher];

    pub fn label(self) -> &'static str {
        match self {
            Self::Smaller => "Smaller file",
            Self::Recommended => "Recommended",
            Self::Higher => "Higher quality",
        }
    }

    fn bits_per_pixel(self) -> f32 {
        match self {
            Self::Smaller => 0.08,
            Self::Recommended => 0.15,
            Self::Higher => 0.25,
        }
    }
}

/// Frame rates offered; `None` keeps the video's own.
pub const FRAME_RATES: [Option<u32>; 6] = [None, Some(24), Some(25), Some(30), Some(50), Some(60)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    pub resolution: Resolution,
    pub frame_rate: Option<u32>,
    pub quality: ExportQuality,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            resolution: Resolution::P1080,
            frame_rate: None,
            quality: ExportQuality::Recommended,
        }
    }
}

/// The encoder settings for exporting `video` with `options`.
pub fn encode_settings(video: &VideoTrack, options: ExportOptions) -> EncodeSettings {
    let (base_width, base_height) = video.output_size();
    let (width, height) = match options.resolution.short_side() {
        Some(short) => {
            let scale = short as f64 / base_width.min(base_height) as f64;
            (
                (base_width as f64 * scale).round() as u32,
                (base_height as f64 * scale).round() as u32,
            )
        }
        None => (base_width, base_height),
    };
    EncodeSettings {
        width: width.max(2) & !1,
        height: height.max(2) & !1,
        frame_rate: options
            .frame_rate
            .unwrap_or_else(|| video.frame_rate().round().clamp(1.0, 60.0) as u32),
        sample_rate: SAMPLE_RATE,
        bits_per_pixel: options.quality.bits_per_pixel(),
    }
}

/// About how big the file will be, in bytes.
pub fn estimated_size(settings: &EncodeSettings, duration: f64) -> f64 {
    let video = settings.width as f64
        * settings.height as f64
        * settings.frame_rate as f64
        * settings.bits_per_pixel as f64;
    (video + AUDIO_BIT_RATE) * duration / 8.0
}

pub enum ExportEvent {
    Progress(f32),
    Done { encoder: &'static str },
    Failed(String),
}

/// A snapshot of the project to render.
pub struct ExportJob {
    pub video: VideoTrack,
    pub captions: CaptionTrack,
    pub texts: CaptionTrack,
    pub duration: f64,
    pub options: ExportOptions,
}

pub fn spawn(
    job: ExportJob,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
) -> flume::Receiver<ExportEvent> {
    let (events, receiver) = flume::unbounded();
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let result = run(&job, &path, &cancel, &events);
            if result.is_err() || cancel.load(Ordering::SeqCst) {
                let _ = std::fs::remove_file(&path);
            }
            let _ = events.send(match result {
                Ok(encoder) => ExportEvent::Done { encoder },
                Err(error) => ExportEvent::Failed(error),
            });
        })
        .expect("failed to start the export thread");
    receiver
}

fn run(
    job: &ExportJob,
    path: &Path,
    cancel: &AtomicBool,
    events: &flume::Sender<ExportEvent>,
) -> Result<&'static str, String> {
    if job.duration <= 0.0 {
        return Err("The timeline is empty".into());
    }
    let settings = encode_settings(&job.video, job.options);
    // Not fatal: without the codec the export falls back to MPEG-4.
    #[cfg(all(target_os = "linux", not(test)))]
    if let Err(error) = crate::openh264::prepare() {
        eprintln!("{error}");
    }
    let mut encoder =
        Encoder::create(path, settings).map_err(|error| format!("Could not start the file: {error}"))?;
    let (width, height) = encoder.size();
    let fps = settings.frame_rate as f64;
    let frames = (job.duration * fps).ceil() as u64;

    let painter = CaptionPainter::new();
    let mut decoders = Decoders::new((width, height), true);
    let mut audio = TrackAudio::new(job.video.audio_plan(0.0), SAMPLE_RATE);
    let mut audio_buffer: Vec<f32> = Vec::new();
    let mut audio_written: u64 = 0;

    for index in 0..frames {
        if cancel.load(Ordering::SeqCst) {
            return Err("Export cancelled".into());
        }
        let time = index as f64 / fps;

        // The clips (with any transition), then captions and text on top.
        let mut canvas = decoders.render_with(&job.video.frame_plan(time), &job.video.overlays(time));
        painter.draw(
            &mut canvas,
            width,
            height,
            job.captions.active_at(time).chain(job.texts.active_at(time)),
        );
        encoder
            .write_video(&canvas)
            .map_err(|error| format!("Could not encode video: {error}"))?;

        // Sound up to the end of this frame.
        let target = (((index + 1) as f64 / fps) * SAMPLE_RATE as f64).round() as u64 * 2;
        while audio_written < target {
            if audio_buffer.is_empty() {
                audio_buffer = audio
                    .next_chunk()
                    .unwrap_or_else(|| vec![0.0; 2048]);
            }
            let take = ((target - audio_written) as usize).min(audio_buffer.len());
            let rest = audio_buffer.split_off(take);
            encoder
                .write_audio(&audio_buffer)
                .map_err(|error| format!("Could not encode audio: {error}"))?;
            audio_written += take as u64;
            audio_buffer = rest;
        }

        if index % 10 == 0 {
            let _ = events.send(ExportEvent::Progress(index as f32 / frames as f32));
        }
    }

    let name = encoder.video_encoder_name();
    encoder
        .finish()
        .map_err(|error| format!("Could not finish the file: {error}"))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::CaptionStyle;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures/rgb-3s.mp4")
    }

    /// Cuts the green second out of the fixture, adds a caption, exports,
    /// and reads the result back.
    #[test]
    fn exports_the_edit_with_captions_and_sound() {
        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        video.append(id);
        video.split_at(1.0);
        video.split_at(2.0);
        let green = video.clip_at(1.5).unwrap().clip.id;
        video.select(Some(green));
        video.delete_selected();
        assert!((video.duration() - 2.0).abs() < 0.05);

        let mut captions = CaptionTrack::default();
        captions.replace_all(vec![(0.0, 2.0, "Hi".into())]);
        captions.select_all();
        captions.apply_style(crate::captions::StyleChange::Color(0x00FF00));

        let out = std::env::temp_dir().join(format!("opencut-export-{}.mp4", std::process::id()));
        let job = ExportJob {
            duration: video.duration(),
            video,
            captions,
            texts: CaptionTrack::default(),
            options: ExportOptions { resolution: Resolution::Source, ..ExportOptions::default() },
        };
        let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
        let encoder = loop {
            match events.recv().unwrap() {
                ExportEvent::Done { encoder } => break encoder,
                ExportEvent::Failed(error) => panic!("{error}"),
                ExportEvent::Progress(_) => {}
            }
        };
        eprintln!("exported with {encoder}");

        let result = media::probe(&out).unwrap();
        assert!((result.duration - 2.0).abs() < 0.15, "{}", result.duration);
        assert!(result.has_audio);
        let size = result.video.unwrap();
        assert_eq!((size.width, size.height), (160, 90));

        // Red, then blue straight after the cut: the green second is gone.
        let mut decoder = media::VideoDecoder::open(&out, 160, 90).unwrap();
        let mut corner = |time: f64| {
            let frame = decoder.frame_at(time).unwrap().unwrap();
            let [b, g, r] = [frame.bgra[0], frame.bgra[1], frame.bgra[2]];
            (r, g, b)
        };
        let (r, g, b) = corner(0.5);
        assert!(r > 150 && g < 80 && b < 80, "{r} {g} {b}");
        let (r, g, b) = corner(1.5);
        assert!(b > 150 && r < 80 && g < 80, "{r} {g} {b}");

        let mut sound = media::AudioDecoder::open(&out, 48_000).unwrap();
        let mut peak = 0.0f32;
        while let Some(samples) = sound.next_samples().unwrap() {
            peak = samples.iter().fold(peak, |p, s| p.max(s.abs()));
        }
        assert!(peak > 0.05, "{peak}");
        let _ = std::fs::remove_file(out);
    }

    /// Red then blue with a one-second dissolve, plus a text item: the
    /// frame on the cut is a mix of both, and the text is burned in.
    #[test]
    fn exports_transitions_and_text() {
        use crate::video_track::{Transition, TransitionKind};

        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        video.append(id);
        video.split_at(1.0);
        video.split_at(2.0);
        let green = video.clip_at(1.5).unwrap().clip.id;
        video.select(Some(green));
        video.delete_selected();
        let red = video.clip_at(0.5).unwrap().clip.id;
        video.set_transition(
            red,
            Some(Transition {
                kind: TransitionKind::Dissolve,
                duration: 1.0,
            }),
        );

        let mut texts = CaptionTrack::default();
        let style = CaptionStyle {
            color: 0x00FF00,
            background: false,
            font_size: 150.0,
            ..CaptionStyle::default()
        };
        texts.add_text(0.0, 2.0, "OK".into(), style, (0.5, 0.5));

        let out = std::env::temp_dir().join(format!("opencut-transition-{}.mp4", std::process::id()));
        let job = ExportJob {
            duration: video.duration(),
            video,
            captions: CaptionTrack::default(),
            texts,
            options: ExportOptions { resolution: Resolution::Source, ..ExportOptions::default() },
        };
        let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
        loop {
            match events.recv().unwrap() {
                ExportEvent::Done { .. } => break,
                ExportEvent::Failed(error) => panic!("{error}"),
                ExportEvent::Progress(_) => {}
            }
        }

        let mut decoder = media::VideoDecoder::open(&out, 160, 90).unwrap();
        // The corner, away from the text, right on the cut: red and blue mixed.
        let frame = decoder.frame_at(1.0).unwrap().unwrap();
        let [b, g, r] = [frame.bgra[0], frame.bgra[1], frame.bgra[2]];
        assert!(r > 60 && b > 60 && g < 60, "expected a red/blue mix, got {r} {g} {b}");
        // Some green text pixels in the middle of the frame.
        let green_pixels = frame
            .bgra
            .chunks_exact(4)
            .filter(|p| p[1] > 150 && p[0] < 120 && p[2] < 120)
            .count();
        assert!(green_pixels > 20, "{green_pixels}");
        let _ = std::fs::remove_file(out);
    }

    /// Blue on the main track (muted), a red overlay at half size in the
    /// top-right corner, and the tone from an audio lane.
    #[test]
    fn exports_overlays_and_audio_lanes() {
        use crate::video_track::LaneKind;

        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        let main = video.append(id).unwrap();
        // Keep only the blue second on the main track, muted.
        video.trim(main, crate::captions::Edge::Start, 2.0);
        video.set_volume(main, 0.0);
        // The red first second as an overlay, half size, top right.
        let overlay = video.add_to_lane(LaneKind::Video, id, 0.0).unwrap();
        video.trim_lane_clip(overlay, crate::captions::Edge::End, -2.0);
        video.set_overlay_layout(overlay, 0.5, (1.0, 0.0));
        video.set_volume(overlay, 0.0);
        // The tone on an audio lane.
        let music = video.add_to_lane(LaneKind::Audio, id, 0.0).unwrap();
        video.trim_lane_clip(music, crate::captions::Edge::End, -2.0);
        assert!((video.duration() - 1.0).abs() < 1e-6);

        let out = std::env::temp_dir().join(format!("opencut-lanes-{}.mp4", std::process::id()));
        let job = ExportJob {
            duration: video.duration(),
            video,
            captions: CaptionTrack::default(),
            texts: CaptionTrack::default(),
            options: ExportOptions { resolution: Resolution::Source, ..ExportOptions::default() },
        };
        let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
        loop {
            match events.recv().unwrap() {
                ExportEvent::Done { .. } => break,
                ExportEvent::Failed(error) => panic!("{error}"),
                ExportEvent::Progress(_) => {}
            }
        }

        let mut decoder = media::VideoDecoder::open(&out, 160, 90).unwrap();
        let frame = decoder.frame_at(0.5).unwrap().unwrap();
        let pixel = |x: u32, y: u32| {
            let i = ((y * frame.width + x) * 4) as usize;
            (frame.bgra[i + 2], frame.bgra[i + 1], frame.bgra[i])
        };
        let (r, _, b) = pixel(140, 10);
        assert!(r > 150 && b < 80, "overlay corner should be red: {r} {b}");
        let (r, _, b) = pixel(20, 80);
        assert!(b > 150 && r < 80, "main track should show blue: {r} {b}");

        let mut sound = media::AudioDecoder::open(&out, 48_000).unwrap();
        let mut peak = 0.0f32;
        while let Some(samples) = sound.next_samples().unwrap() {
            peak = samples.iter().fold(peak, |p, s| p.max(s.abs()));
        }
        assert!(peak > 0.05, "the audio lane should be heard: {peak}");
        let _ = std::fs::remove_file(out);
    }

    #[test]
    fn export_size_follows_format_and_resolution() {
        use crate::video_track::Aspect;
        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        video.append(id);
        let size = |video: &VideoTrack, resolution| {
            let s = encode_settings(video, ExportOptions { resolution, ..ExportOptions::default() });
            (s.width, s.height, s.frame_rate)
        };
        assert_eq!(size(&video, Resolution::Source), (160, 90, 30));
        assert_eq!(size(&video, Resolution::P1080), (1920, 1080, 30));
        video.set_aspect(Aspect::Portrait9x16);
        assert_eq!(size(&video, Resolution::P720), (720, 1280, 30));
        let settings = encode_settings(&video, ExportOptions::default());
        let megabytes = estimated_size(&settings, 60.0) / 1e6;
        assert!(megabytes > 30.0 && megabytes < 100.0, "{megabytes}");
    }

    /// A 16:9 clip in a 9:16 export: Fit leaves black bars, Fill covers.
    #[test]
    fn vertical_export_fits_or_fills() {
        use crate::video_track::{Aspect, FitMode};
        let path = fixture();
        let info = media::probe(&path).unwrap();
        for (fit, expect_bars) in [(FitMode::Fit, true), (FitMode::Fill, false)] {
            let mut video = VideoTrack::default();
            let id = video.add_media(path.clone(), info.clone());
            let clip = video.append(id).unwrap();
            video.trim(clip, crate::captions::Edge::End, -2.0);
            video.set_aspect(Aspect::Portrait9x16);
            video.set_fit(clip, fit);
            let out = std::env::temp_dir().join(format!("opencut-fit-{}-{fit:?}.mp4", std::process::id()));
            let job = ExportJob {
                duration: video.duration(),
                video,
                captions: CaptionTrack::default(),
                texts: CaptionTrack::default(),
                options: ExportOptions { resolution: Resolution::P720, ..ExportOptions::default() },
            };
            let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
            loop {
                match events.recv().unwrap() {
                    ExportEvent::Done { .. } => break,
                    ExportEvent::Failed(error) => panic!("{error}"),
                    ExportEvent::Progress(_) => {}
                }
            }
            let probed = media::probe(&out).unwrap().video.unwrap();
            assert_eq!((probed.width, probed.height), (720, 1280));
            let mut decoder = media::VideoDecoder::open(&out, 72, 128).unwrap();
            let frame = decoder.frame_at(0.5).unwrap().unwrap();
            // Near the top edge, middle column.
            let i = ((4 * frame.width + frame.width / 2) * 4) as usize;
            let red = frame.bgra[i + 2];
            assert_eq!(red < 40, expect_bars, "{fit:?}: top edge red = {red}");
            let _ = std::fs::remove_file(out);
        }
    }

    /// The 3 s red/green/blue clip at 2× with a fade-out: 1.5 s long, each
    /// color for half a second, and the sound fading to nothing.
    #[test]
    fn exports_speed_and_fades() {
        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        let clip = video.append(id).unwrap();
        video.set_speed(clip, 2.0);
        video.set_fades(clip, 0.0, 0.5);
        assert!((video.duration() - 1.5).abs() < 1e-9);

        let out = std::env::temp_dir().join(format!("opencut-speed-{}.mp4", std::process::id()));
        let job = ExportJob {
            duration: video.duration(),
            video,
            captions: CaptionTrack::default(),
            texts: CaptionTrack::default(),
            options: ExportOptions { resolution: Resolution::Source, ..ExportOptions::default() },
        };
        let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
        loop {
            match events.recv().unwrap() {
                ExportEvent::Done { .. } => break,
                ExportEvent::Failed(error) => panic!("{error}"),
                ExportEvent::Progress(_) => {}
            }
        }
        let probed = media::probe(&out).unwrap();
        assert!((probed.duration - 1.5).abs() < 0.1, "{}", probed.duration);

        let mut decoder = media::VideoDecoder::open(&out, 160, 90).unwrap();
        let mut color = |time: f64| {
            let f = decoder.frame_at(time).unwrap().unwrap();
            let (r, g, b) = (f.bgra[2], f.bgra[1], f.bgra[0]);
            if r > g && r > b { 'r' } else if g > b { 'g' } else { 'b' }
        };
        assert_eq!((color(0.25), color(0.75), color(1.25)), ('r', 'g', 'b'));

        let mut sound = media::AudioDecoder::open(&out, 48_000).unwrap();
        let mut samples = Vec::new();
        while let Some(chunk) = sound.next_samples().unwrap() {
            samples.extend(chunk);
        }
        let peak = |from: f64, to: f64| {
            let (a, b) = ((from * 48_000.0) as usize * 2, (to * 48_000.0) as usize * 2);
            samples[a..b.min(samples.len())].iter().fold(0.0f32, |p, s| p.max(s.abs()))
        };
        let steady = peak(0.3, 0.7);
        assert!(steady > 0.05, "the tone plays at 2×: {steady}");
        assert!(peak(1.42, 1.48) < steady * 0.2, "faded out at the end");
        let _ = std::fs::remove_file(out);
    }

    /// A tilted, half-size blue main clip, a see-through photo over it,
    /// and a freeze frame after it.
    #[test]
    fn exports_looks_photos_and_freeze_frames() {
        use crate::look::{ColorAdjust, Look};
        use crate::video_track::LaneKind;

        let dir = std::env::temp_dir();
        let photo = dir.join(format!("opencut-photo-{}.png", std::process::id()));
        // Left half opaque green, right half transparent.
        image::RgbaImage::from_fn(80, 80, |x, _| {
            image::Rgba(if x < 40 { [0, 255, 0, 255] } else { [255, 255, 255, 0] })
        })
        .save(&photo)
        .unwrap();

        let path = fixture();
        let info = media::probe(&path).unwrap();
        let mut video = VideoTrack::default();
        let id = video.add_media(path, info);
        let main = video.append(id).unwrap();
        video.trim(main, crate::captions::Edge::Start, 2.0);
        video.set_look(main, Look { zoom: 0.5, rotation: 90.0, ..Look::default() });
        let frozen = video.freeze_at(0.9, 1.0).unwrap();
        video.set_look(frozen, Look { color: ColorAdjust { saturation: -1.0, ..Default::default() }, ..Look::default() });
        let info = media::probe(&photo).unwrap();
        assert!(info.still && !info.has_audio);
        let photo_id = video.add_media(photo.clone(), info);
        let over = video.add_to_lane(LaneKind::Video, photo_id, 0.0).unwrap();
        video.trim_lane_clip(over, crate::captions::Edge::End, -4.5);
        video.set_overlay_layout(over, 0.5, (0.0, 0.0));

        let out = dir.join(format!("opencut-looks-{}.mp4", std::process::id()));
        let job = ExportJob {
            duration: video.duration(),
            video,
            captions: CaptionTrack::default(),
            texts: CaptionTrack::default(),
            options: ExportOptions { resolution: Resolution::Source, ..ExportOptions::default() },
        };
        let events = spawn(job, out.clone(), Arc::new(AtomicBool::new(false)));
        loop {
            match events.recv().unwrap() {
                ExportEvent::Done { .. } => break,
                ExportEvent::Failed(error) => panic!("{error}"),
                ExportEvent::Progress(_) => {}
            }
        }
        let mut decoder = media::VideoDecoder::open(&out, 160, 90).unwrap();
        let mut pixel = |time: f64, x: u32, y: u32| {
            let frame = decoder.frame_at(time).unwrap().unwrap();
            let i = ((y * frame.width + x) * 4) as usize;
            (frame.bgra[i + 2], frame.bgra[i + 1], frame.bgra[i])
        };
        // 45 wide and 80 tall once turned: blue in the middle, black beside.
        let (r, g, b) = pixel(0.3, 80, 45);
        assert!(b > 150 && r < 80 && g < 80, "middle: {r} {g} {b}");
        let (r, g, b) = pixel(0.3, 120, 45);
        assert!(r < 40 && g < 40 && b < 40, "beside: {r} {g} {b}");
        // The photo fits the 90-high frame, at half: 45x45 in the corner.
        let (r, g, b) = pixel(0.3, 8, 20);
        assert!(g > 150 && r < 80 && b < 80, "photo: {r} {g} {b}");
        let (r, g, b) = pixel(0.3, 38, 20);
        assert!(r < 40 && g < 40 && b < 40, "see-through half: {r} {g} {b}");
        // The freeze frame, in gray, filling the frame.
        let (r, g, b) = pixel(1.4, 80, 45);
        assert!(r.abs_diff(b) < 12 && g.abs_diff(b) < 12 && b > 10, "gray: {r} {g} {b}");
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_file(photo);
    }

    /// Downloads Cisco's codec, so it only runs when asked for:
    /// `cargo test -p opencut-editor openh264 -- --ignored`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs the network"]
    fn openh264_encodes_h264() {
        crate::openh264::prepare().unwrap();
        let out = std::env::temp_dir().join(format!("opencut-h264-{}.mp4", std::process::id()));
        let settings = EncodeSettings {
            width: 320,
            height: 180,
            frame_rate: 30,
            sample_rate: SAMPLE_RATE,
            bits_per_pixel: 0.2,
        };
        let mut encoder = Encoder::create(&out, settings).unwrap();
        assert_eq!(encoder.video_encoder_name(), "openh264");
        for index in 0..90u32 {
            let red = if index < 45 { 220 } else { 20 };
            encoder.write_video(&[20u8, 20, red, 255].repeat(320 * 180)).unwrap();
            encoder.write_audio(&vec![0.0; 3200]).unwrap();
        }
        encoder.finish().unwrap();
        let info = media::probe(&out).unwrap();
        assert!((info.duration - 3.0).abs() < 0.1, "{}", info.duration);
        let mut decoder = media::VideoDecoder::open(&out, 320, 180).unwrap();
        let mut red = |time| decoder.frame_at(time).unwrap().unwrap().bgra[2];
        // Backwards too: seeking needs the keyframes marked.
        assert!(red(0.5) > 180 && red(2.5) < 60 && red(1.0) > 180);
        let _ = std::fs::remove_file(out);
    }
}
