use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling::{self, Flags};

use crate::{Error, init, seek, stream_start};

/// A decoded frame, scaled down to fit the requested size.
#[derive(Clone, Debug)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed BGRA rows, `width * height * 4` bytes.
    pub bgra: Vec<u8>,
    /// Seconds into the file.
    pub time: f64,
}

/// How far ahead decoding forward beats seeking to a keyframe.
const FORWARD_LIMIT: f64 = 2.0;

pub struct VideoDecoder {
    input: ffmpeg::format::context::Input,
    stream: usize,
    decoder: ffmpeg::decoder::Video,
    time_base: f64,
    start: f64,
    max_size: (u32, u32),
    upscale: bool,
    cover: bool,
    scaler: Option<(scaling::Context, u32, u32)>,
    /// Latest decoded frame at or before the last request.
    current: Option<(f64, ffmpeg::frame::Video)>,
    /// A frame decoded past the last request, kept for the next one.
    pending: Option<(f64, ffmpeg::frame::Video)>,
    at_end: bool,
}

impl VideoDecoder {
    /// Opens the file's best video stream. Frames come out scaled to fit
    /// within `max_width` x `max_height`, keeping their aspect.
    pub fn open(path: &Path, max_width: u32, max_height: u32) -> Result<Self, Error> {
        init();
        let input = ffmpeg::format::input(path)?;
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or(ffmpeg::Error::StreamNotFound)?;
        let index = stream.index();
        let time_base = f64::from(stream.time_base());
        let start = stream_start(&stream);
        let mut context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?;
        if let Ok(parallelism) = std::thread::available_parallelism() {
            context.set_threading(ffmpeg::threading::Config {
                kind: ffmpeg::threading::Type::Frame,
                count: parallelism.get().min(8),
            });
        }
        let decoder = context.decoder().video()?;
        Ok(Self {
            input,
            stream: index,
            decoder,
            time_base,
            start,
            max_size: (max_width.max(2), max_height.max(2)),
            upscale: false,
            cover: false,
            scaler: None,
            current: None,
            pending: None,
            at_end: false,
        })
    }

    /// Also scales frames up to fill the size, not only down.
    pub fn with_upscale(mut self) -> Self {
        self.upscale = true;
        self
    }

    /// Scales frames to cover the whole size instead of fitting inside it
    /// (the caller crops the overflow).
    pub fn with_cover(mut self) -> Self {
        self.cover = true;
        self.upscale = true;
        self
    }

    /// The frame on screen at `time` seconds into the file.
    pub fn frame_at(&mut self, time: f64) -> Result<Option<VideoFrame>, Error> {
        let time = time.max(0.0);
        let behind = self.current.as_ref().is_some_and(|(t, _)| time + 1e-3 < *t);
        let far_ahead = self
            .current
            .as_ref()
            .or(self.pending.as_ref())
            .is_none_or(|(t, _)| time > t + FORWARD_LIMIT);
        if behind || far_ahead {
            seek(&mut self.input, time + self.start)?;
            self.decoder.flush();
            self.current = None;
            self.pending = None;
            self.at_end = false;
        }

        loop {
            if let Some((t, _)) = &self.pending {
                if *t <= time + 1e-3 || self.current.is_none() {
                    self.current = self.pending.take();
                } else {
                    break;
                }
            }
            match self.decode_next()? {
                Some(next) => self.pending = Some(next),
                None => break,
            }
        }

        let Some((t, frame)) = self.current.take() else {
            return Ok(None);
        };
        let result = self.convert(&frame, t);
        self.current = Some((t, frame));
        result.map(Some)
    }

    fn decode_next(&mut self) -> Result<Option<(f64, ffmpeg::frame::Video)>, Error> {
        let mut frame = ffmpeg::frame::Video::empty();
        loop {
            if self.decoder.receive_frame(&mut frame).is_ok() {
                let pts = frame.timestamp().or(frame.pts()).unwrap_or(0);
                return Ok(Some((pts as f64 * self.time_base - self.start, frame)));
            }
            if self.at_end {
                return Ok(None);
            }
            match self.input.packets().find(|(stream, _)| stream.index() == self.stream) {
                Some((_, packet)) => {
                    // A bad packet only loses its frame.
                    let _ = self.decoder.send_packet(&packet);
                }
                None => {
                    self.at_end = true;
                    let _ = self.decoder.send_eof();
                }
            }
        }
    }

    fn convert(&mut self, frame: &ffmpeg::frame::Video, time: f64) -> Result<VideoFrame, Error> {
        let (source_width, source_height) = (frame.width(), frame.height());
        let (max_width, max_height) = self.max_size;
        let (across, down) = (
            max_width as f64 / source_width as f64,
            max_height as f64 / source_height as f64,
        );
        let scale = if self.cover { across.max(down) } else { across.min(down) };
        let scale = if self.upscale { scale } else { scale.min(1.0) };
        let width = ((source_width as f64 * scale) as u32).max(2) & !1;
        let height = ((source_height as f64 * scale) as u32).max(2) & !1;

        let rebuild = !matches!(&self.scaler, Some((_, w, h)) if *w == source_width && *h == source_height)
            || self
                .scaler
                .as_ref()
                .is_some_and(|(s, _, _)| s.input().format != frame.format());
        if rebuild {
            let context = scaling::Context::get(
                frame.format(),
                source_width,
                source_height,
                Pixel::BGRA,
                width,
                height,
                Flags::BILINEAR,
            )?;
            self.scaler = Some((context, source_width, source_height));
        }
        let (scaler, _, _) = self.scaler.as_mut().expect("scaler was just built");
        let mut output = ffmpeg::frame::Video::empty();
        scaler.run(frame, &mut output)?;

        let (width, height) = (output.width(), output.height());
        let stride = output.stride(0);
        let row = width as usize * 4;
        let data = output.data(0);
        let mut bgra = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            bgra.extend_from_slice(&data[y * stride..y * stride + row]);
        }
        Ok(VideoFrame {
            width,
            height,
            bgra,
            time,
        })
    }
}
