use std::path::Path;

use ffmpeg::ChannelLayout;
use ffmpeg::format::Pixel;
use ffmpeg::format::Sample;
use ffmpeg::format::sample::Type as SampleType;
use ffmpeg::software::scaling::{self, Flags};
use ffmpeg::{Rational, codec, encoder, format};
use ffmpeg_next as ffmpeg;

use crate::{Error, init};

/// Video encoders to try, best first. The platform ones are H.264 from the
/// system (no GPL code); MPEG-4 Part 2 is FFmpeg's own and always there.
const VIDEO_ENCODERS: [&str; 5] =
    ["h264_videotoolbox", "h264_mf", "h264_mediacodec", "libopenh264", "mpeg4"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncodeSettings {
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    /// Audio sample rate; `write_audio` takes stereo samples at this rate.
    pub sample_rate: u32,
    /// Video bits per pixel per frame: 0.15 is good, ~9 Mb/s at 1080p30.
    pub bits_per_pixel: f32,
}

/// Writes an MP4 from BGRA frames and interleaved stereo `f32` audio.
/// Call [`Encoder::write_video`] and [`Encoder::write_audio`] in time
/// order (roughly interleaved), then [`Encoder::finish`].
pub struct Encoder {
    output: format::context::Output,
    video: encoder::Video,
    video_stream: usize,
    video_time_base: Rational,
    scaler: scaling::Context,
    frame_index: i64,
    audio: encoder::Audio,
    audio_stream: usize,
    audio_time_base: Rational,
    audio_frame_size: usize,
    /// Samples waiting to fill an encoder frame (interleaved stereo).
    audio_pending: Vec<f32>,
    audio_samples: i64,
    video_encoder_name: &'static str,
}

impl Encoder {
    pub fn create(path: &Path, settings: EncodeSettings) -> Result<Self, Error> {
        init();
        let width = settings.width.max(2) & !1;
        let height = settings.height.max(2) & !1;
        let fps = settings.frame_rate.clamp(1, 120) as i32;
        let mut output = format::output(path)?;
        let global_header = output
            .format()
            .flags()
            .contains(format::Flags::GLOBAL_HEADER);

        // Video: the first encoder that opens with these settings.
        let mut opened = None;
        for name in VIDEO_ENCODERS {
            let Some(codec) = encoder::find_by_name(name) else {
                continue;
            };
            let Ok(video_codec) = codec.video() else {
                continue;
            };
            let supported: Vec<Pixel> = video_codec.formats().map(|f| f.collect()).unwrap_or_default();
            let pixel = [Pixel::YUV420P, Pixel::NV12]
                .into_iter()
                .find(|pixel| supported.is_empty() || supported.contains(pixel))
                .unwrap_or(Pixel::YUV420P);
            let mut video = codec::context::Context::new_with_codec(codec)
                .encoder()
                .video()?;
            video.set_width(width);
            video.set_height(height);
            video.set_format(pixel);
            video.set_time_base(Rational(1, fps));
            video.set_frame_rate(Some(Rational(fps, 1)));
            video.set_gop(fps as u32 * 2);
            video.set_max_b_frames(0);
            let bits = settings.bits_per_pixel.clamp(0.02, 1.0) as f64;
            let bit_rate = (width as f64 * height as f64 * fps as f64 * bits) as usize;
            video.set_bit_rate(bit_rate.clamp(500_000, 120_000_000));
            if global_header {
                video.set_flags(codec::Flags::GLOBAL_HEADER);
            }
            let mut options = ffmpeg::Dictionary::new();
            if name == "h264_videotoolbox" {
                // Use Apple's software encoder when the hardware one can't
                // take this size or isn't there.
                options.set("allow_sw", "1");
            }
            if name == "h264_mediacodec" {
                // Android's MediaCodec through the NDK, without a Java VM.
                options.set("ndk_codec", "1");
            }
            if let Ok(encoder) = video.open_as_with(codec, options) {
                opened = Some((encoder, codec, pixel, name));
                break;
            }
        }
        let (video, video_codec, pixel, video_encoder_name) =
            opened.ok_or(ffmpeg::Error::EncoderNotFound)?;
        let video_stream = {
            let mut stream = output.add_stream(video_codec)?;
            stream.set_time_base(Rational(1, fps));
            stream.set_parameters(&video);
            stream.index()
        };

        // Audio: FFmpeg's own AAC encoder.
        let aac = encoder::find(codec::Id::AAC).ok_or(ffmpeg::Error::EncoderNotFound)?;
        let mut audio = codec::context::Context::new_with_codec(aac)
            .encoder()
            .audio()?;
        let rate = settings.sample_rate as i32;
        audio.set_rate(rate);
        audio.set_format(Sample::F32(SampleType::Planar));
        audio.set_channel_layout(ChannelLayout::default(2));
        audio.set_time_base(Rational(1, rate));
        audio.set_bit_rate(192_000);
        if global_header {
            audio.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        let audio = audio.open_as(aac)?;
        let audio_frame_size = (audio.frame_size() as usize).max(1024);
        let audio_stream = {
            let mut stream = output.add_stream(aac)?;
            stream.set_time_base(Rational(1, rate));
            stream.set_parameters(&audio);
            stream.index()
        };

        output.write_header()?;
        // The muxer may change the streams' time bases.
        let video_time_base = output.stream(video_stream).unwrap().time_base();
        let audio_time_base = output.stream(audio_stream).unwrap().time_base();

        let scaler = scaling::Context::get(
            Pixel::BGRA,
            width,
            height,
            pixel,
            width,
            height,
            Flags::BILINEAR,
        )?;

        Ok(Self {
            output,
            video,
            video_stream,
            video_time_base,
            scaler,
            frame_index: 0,
            audio,
            audio_stream,
            audio_time_base,
            audio_frame_size,
            audio_pending: Vec::new(),
            audio_samples: 0,
            video_encoder_name,
        })
    }

    /// The video encoder in use, e.g. `h264_videotoolbox`.
    pub fn video_encoder_name(&self) -> &'static str {
        self.video_encoder_name
    }

    pub fn size(&self) -> (u32, u32) {
        (self.video.width(), self.video.height())
    }

    /// Adds the next frame: tightly packed BGRA at the output size.
    pub fn write_video(&mut self, bgra: &[u8]) -> Result<(), Error> {
        let (width, height) = self.size();
        let mut source = ffmpeg::frame::Video::new(Pixel::BGRA, width, height);
        let stride = source.stride(0);
        let row = width as usize * 4;
        let data = source.data_mut(0);
        for y in 0..height as usize {
            data[y * stride..y * stride + row].copy_from_slice(&bgra[y * row..(y + 1) * row]);
        }
        let mut frame = ffmpeg::frame::Video::empty();
        self.scaler.run(&source, &mut frame)?;
        frame.set_pts(Some(self.frame_index));
        self.frame_index += 1;
        self.video.send_frame(&frame)?;
        self.drain_video()
    }

    /// Adds interleaved stereo samples at the settings' sample rate.
    pub fn write_audio(&mut self, samples: &[f32]) -> Result<(), Error> {
        self.audio_pending.extend_from_slice(samples);
        let chunk = self.audio_frame_size * 2;
        while self.audio_pending.len() >= chunk {
            let rest = self.audio_pending.split_off(chunk);
            let block = std::mem::replace(&mut self.audio_pending, rest);
            self.encode_audio(&block)?;
        }
        Ok(())
    }

    fn encode_audio(&mut self, interleaved: &[f32]) -> Result<(), Error> {
        let count = interleaved.len() / 2;
        let mut frame = ffmpeg::frame::Audio::new(
            Sample::F32(SampleType::Planar),
            count,
            ChannelLayout::default(2),
        );
        frame.set_rate(self.audio.rate());
        for channel in 0..2 {
            let plane = frame.plane_mut::<f32>(channel);
            for (index, sample) in plane.iter_mut().enumerate().take(count) {
                *sample = interleaved[index * 2 + channel];
            }
        }
        frame.set_pts(Some(self.audio_samples));
        self.audio_samples += count as i64;
        self.audio.send_frame(&frame)?;
        self.drain_audio()
    }

    fn drain_video(&mut self) -> Result<(), Error> {
        let mut packet = ffmpeg::Packet::empty();
        while self.video.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.video_stream);
            packet.rescale_ts(self.video.time_base(), self.video_time_base);
            packet.write_interleaved(&mut self.output)?;
        }
        Ok(())
    }

    fn drain_audio(&mut self) -> Result<(), Error> {
        let mut packet = ffmpeg::Packet::empty();
        while self.audio.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.audio_stream);
            packet.rescale_ts(self.audio.time_base(), self.audio_time_base);
            packet.write_interleaved(&mut self.output)?;
        }
        Ok(())
    }

    /// Flushes both encoders and closes the file.
    pub fn finish(mut self) -> Result<(), Error> {
        if !self.audio_pending.is_empty() {
            let block = std::mem::take(&mut self.audio_pending);
            self.encode_audio(&block)?;
        }
        self.video.send_eof()?;
        self.drain_video()?;
        self.audio.send_eof()?;
        self.drain_audio()?;
        self.output.write_trailer()
    }
}
