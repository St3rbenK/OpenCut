//! Renders the timeline to an MP4: each frame is the video under it (fit
//! and centered on black) with its captions drawn on top, and the sound is
//! the video track's audio, as playback hears it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use media::{EncodeSettings, Encoder};

use crate::audio::TrackAudio;
use crate::caption_render::CaptionPainter;
use crate::captions::CaptionTrack;
use crate::render::Decoders;
use crate::video_track::VideoTrack;

const SAMPLE_RATE: u32 = 48_000;
/// Exports fit in this box, keeping the first clip's shape.
const MAX_SIZE: (u32, u32) = (1920, 1080);

pub(crate) enum ExportEvent {
    Progress(f32),
    Done { encoder: &'static str },
    Failed(String),
}

/// A snapshot of the project to render.
pub(crate) struct ExportJob {
    pub video: VideoTrack,
    pub captions: CaptionTrack,
    pub texts: CaptionTrack,
    pub duration: f64,
}

impl ExportJob {
    /// Size and frame rate from the first clip with a picture.
    fn settings(&self) -> EncodeSettings {
        let first = self.video.placed().find_map(|placed| {
            self.video
                .asset(placed.clip.media)
                .and_then(|asset| asset.info.video)
        });
        let (width, height, frame_rate) = match first {
            Some(video) => {
                let scale = (MAX_SIZE.0 as f64 / video.width as f64)
                    .min(MAX_SIZE.1 as f64 / video.height as f64)
                    .min(1.0);
                (
                    (video.width as f64 * scale) as u32,
                    (video.height as f64 * scale) as u32,
                    video.frame_rate.round().clamp(1.0, 60.0) as u32,
                )
            }
            None => (MAX_SIZE.0, MAX_SIZE.1, 30),
        };
        EncodeSettings {
            width,
            height,
            frame_rate,
            sample_rate: SAMPLE_RATE,
        }
    }
}

pub(crate) fn spawn(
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
    let settings = job.settings();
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
            .join("../../crates/media/tests/fixtures/rgb-3s.mp4")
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
}
