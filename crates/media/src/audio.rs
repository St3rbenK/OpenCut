use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg::ChannelLayout;
use ffmpeg::format::Sample;
use ffmpeg::format::sample::Type as SampleType;
use ffmpeg::software::resampling;

use crate::{Error, init, seek, stream_start};

/// Seconds decoded and thrown away before the moment sought: a coder needs
/// what comes before to get a sound right, some of them quite a bit.
const LEAD_IN: f64 = 0.1;

/// Decodes a file's best audio stream to interleaved stereo `f32`.
pub struct AudioDecoder {
    input: ffmpeg::format::context::Input,
    stream: usize,
    decoder: ffmpeg::decoder::Audio,
    resampler: Option<resampling::Context>,
    time_base: f64,
    start: f64,
    rate: u32,
    /// Samples before this time (seconds into the file) are dropped.
    skip_until: f64,
    at_end: bool,
}

impl AudioDecoder {
    pub fn open(path: &Path, rate: u32) -> Result<Self, Error> {
        init();
        let input = ffmpeg::format::input(path)?;
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Audio)
            .ok_or(ffmpeg::Error::StreamNotFound)?;
        let index = stream.index();
        let time_base = f64::from(stream.time_base());
        let start = stream_start(&stream);
        let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?
            .decoder()
            .audio()?;
        Ok(Self {
            input,
            stream: index,
            decoder,
            resampler: None,
            time_base,
            start,
            rate,
            skip_until: 0.0,
            at_end: false,
        })
    }

    /// Continues from `time` seconds into the file.
    pub fn seek(&mut self, time: f64) -> Result<(), Error> {
        seek(&mut self.input, (time - LEAD_IN).max(0.0) + self.start)?;
        self.decoder.flush();
        // It still holds the end of what was read before.
        self.resampler = None;
        self.skip_until = time.max(0.0);
        self.at_end = false;
        Ok(())
    }

    /// The next decoded stretch of samples (stereo, interleaved), or `None`
    /// at the end of the file.
    pub fn next_samples(&mut self) -> Result<Option<Vec<f32>>, Error> {
        let mut frame = ffmpeg::frame::Audio::empty();
        loop {
            if self.decoder.receive_frame(&mut frame).is_ok() {
                let time = frame.timestamp().or(frame.pts()).map(|pts| pts as f64 * self.time_base - self.start);
                // The resampler gives out sound it held back first.
                let late = self.resampler.as_ref().map(resampling::Delay::from);
                let time = time.map(|time| time - late.map_or(0.0, |late| late.output as f64 / self.rate as f64));
                let mut samples = self.resample(&frame)?;
                if let Some(time) = time {
                    if time < self.skip_until {
                        let skip = (((self.skip_until - time) * self.rate as f64).round() as usize * 2)
                            .min(samples.len());
                        samples.drain(..skip);
                    }
                }
                if samples.is_empty() {
                    continue;
                }
                return Ok(Some(samples));
            }
            if self.at_end {
                return Ok(None);
            }
            match self.input.packets().find(|(stream, _)| stream.index() == self.stream) {
                Some((_, packet)) => {
                    let _ = self.decoder.send_packet(&packet);
                }
                None => {
                    self.at_end = true;
                    let _ = self.decoder.send_eof();
                }
            }
        }
    }

    fn resample(&mut self, frame: &ffmpeg::frame::Audio) -> Result<Vec<f32>, Error> {
        let mut layout = frame.channel_layout();
        if layout.is_empty() || layout.channels() == 0 {
            layout = ChannelLayout::default(i32::from(frame.channels()).max(1));
        }
        let output_format = Sample::F32(SampleType::Packed);
        let stale = self.resampler.as_ref().is_none_or(|resampler| {
            resampler.input().format != frame.format()
                || resampler.input().rate != frame.rate()
                || resampler.input().channel_layout != layout
        });
        if stale {
            self.resampler = Some(resampling::Context::get(
                frame.format(),
                layout.clone(),
                frame.rate(),
                output_format,
                ChannelLayout::default(2),
                self.rate,
            )?);
        }
        let resampler = self.resampler.as_mut().expect("resampler was just built");
        let mut output = ffmpeg::frame::Audio::empty();
        let mut input = frame.clone();
        input.set_channel_layout(layout);
        resampler.run(&input, &mut output)?;
        let count = output.samples() * 2;
        let bytes = output.data(0);
        Ok(bytes[..count * 4]
            .chunks_exact(4)
            .map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }
}
