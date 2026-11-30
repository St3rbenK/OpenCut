//! Decoding for OpenCut, on the FFmpeg build that `setup/setup.ts` makes.
//!
//! [`probe`] reads what a file holds, [`VideoDecoder`] gives the frame
//! shown at any time (decoding forward while playing, seeking otherwise),
//! [`AudioDecoder`] gives interleaved stereo `f32` samples from any time,
//! and [`Encoder`] writes an MP4 back out.

use std::path::Path;
use std::sync::Once;

use ffmpeg_next as ffmpeg;

mod audio;
mod encode;
mod video;

pub use audio::AudioDecoder;
pub use encode::{EncodeSettings, Encoder};
pub use video::{VideoDecoder, VideoFrame};

pub type Error = ffmpeg::Error;

/// Sets FFmpeg up once; every entry point calls it.
pub fn init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = ffmpeg::init();
        ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Error);
    });
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MediaInfo {
    /// Seconds.
    pub duration: f64,
    /// Present when the file has a video stream.
    pub video: Option<VideoInfo>,
    pub has_audio: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
}

/// Reads a file's duration and streams without decoding it.
pub fn probe(path: &Path) -> Result<MediaInfo, Error> {
    init();
    let input = ffmpeg::format::input(path)?;
    let mut duration = if input.duration() > 0 {
        input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE)
    } else {
        0.0
    };

    let video = match input.streams().best(ffmpeg::media::Type::Video) {
        Some(stream) => {
            let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?
                .decoder()
                .video()?;
            if duration <= 0.0 && stream.duration() > 0 {
                duration = stream.duration() as f64 * f64::from(stream.time_base());
            }
            let rate = stream.avg_frame_rate();
            Some(VideoInfo {
                width: decoder.width(),
                height: decoder.height(),
                frame_rate: if rate.denominator() != 0 && rate.numerator() > 0 {
                    f64::from(rate)
                } else {
                    30.0
                },
            })
        }
        None => None,
    };
    let has_audio = input.streams().best(ffmpeg::media::Type::Audio).is_some();
    if video.is_none() && !has_audio {
        return Err(ffmpeg::Error::StreamNotFound);
    }
    Ok(MediaInfo {
        duration,
        video,
        has_audio,
    })
}

/// The loudness outline of a file's sound: the peak level (0..1) of each
/// `1/per_second` of a second, for drawing waveforms.
pub fn peaks(path: &Path, per_second: u32) -> Result<Vec<f32>, Error> {
    const RATE: u32 = 8_000;
    let mut decoder = AudioDecoder::open(path, RATE)?;
    let bucket = (RATE / per_second.max(1)).max(1) as usize;
    let mut peaks = Vec::new();
    let (mut peak, mut count) = (0.0f32, 0usize);
    while let Some(samples) = decoder.next_samples()? {
        for frame in samples.chunks_exact(2) {
            peak = peak.max(frame[0].abs().max(frame[1].abs()));
            count += 1;
            if count == bucket {
                peaks.push(peak.min(1.0));
                (peak, count) = (0.0, 0);
            }
        }
    }
    if count > 0 {
        peaks.push(peak.min(1.0));
    }
    Ok(peaks)
}

/// Seconds of a stream's own start, which timestamps are measured from.
fn stream_start(stream: &ffmpeg::format::stream::Stream) -> f64 {
    let start = stream.start_time();
    if start == ffmpeg::ffi::AV_NOPTS_VALUE {
        0.0
    } else {
        start as f64 * f64::from(stream.time_base())
    }
}

/// Seeks the whole file to the keyframe at or before `seconds`.
fn seek(input: &mut ffmpeg::format::context::Input, seconds: f64) -> Result<(), Error> {
    let ts = (seconds.max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
    input.seek(ts, ..ts)
}
