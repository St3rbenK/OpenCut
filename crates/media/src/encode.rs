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

#[cfg(target_os = "linux")]
static OPENH264: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Points the encoder at Cisco's OpenH264 library; without it Linux
/// exports fall back to MPEG-4 Part 2, which fewer players open.
#[cfg(target_os = "linux")]
pub fn set_openh264(library: &Path) {
    *OPENH264.lock().unwrap() = Some(library.to_path_buf());
}

/// The encoder behind the video stream.
enum VideoEncoder {
    Ffmpeg(encoder::Video),
    #[cfg(target_os = "linux")]
    OpenH264(Box<openh264::encoder::Encoder>, Rational),
}

/// Cisco's encoder, set up like the others.
#[cfg(target_os = "linux")]
fn open_openh264(size: (u32, u32), fps: i32, bit_rate: usize) -> Option<openh264::encoder::Encoder> {
    use openh264::encoder::{
        BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, RateControlMode, UsageType,
    };
    let library = OPENH264.lock().unwrap().clone()?;
    // Checks the file against the known releases before loading it.
    let api = || openh264::OpenH264API::from_blob_path(&library).ok();
    let config = EncoderConfig::new()
        .usage_type(UsageType::CameraVideoRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .bitrate(BitRate::from_bps(bit_rate as u32))
        .max_frame_rate(FrameRate::from_hz(fps as f32))
        .intra_frame_period(IntraFramePeriod::from_num_frames(fps as u32 * 2))
        // Dropping frames to hit the bit rate is for calls, not exports.
        .skip_frames(false);
    // It only sets itself up on the first frame: try one, so that a setup it
    // refuses falls back to the next encoder instead of failing the export.
    let (width, height) = (size.0 as usize, size.1 as usize);
    let (luma, chroma) = (vec![16u8; width * height], vec![128u8; width / 2 * (height / 2)]);
    let blank = openh264::formats::YUVSlices::new(
        (&luma, &chroma, &chroma),
        (width, height),
        (width, width / 2, width / 2),
    );
    Encoder::with_api_config(api()?, config.clone()).ok()?.encode(&blank).ok()?;
    Encoder::with_api_config(api()?, config).ok()
}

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
    video: VideoEncoder,
    size: (u32, u32),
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
        let bits = settings.bits_per_pixel.clamp(0.02, 1.0) as f64;
        let bit_rate = ((width as f64 * height as f64 * fps as f64 * bits) as usize).clamp(500_000, 120_000_000);
        let mut opened = None;
        for name in VIDEO_ENCODERS {
            #[cfg(target_os = "linux")]
            if name == "mpeg4" && width.max(height) <= 3840 && width.min(height) <= 2160 {
                if let Some(encoder) = open_openh264((width, height), fps, bit_rate) {
                    let video = VideoEncoder::OpenH264(Box::new(encoder), Rational(1, fps));
                    opened = Some((video, None, Pixel::YUV420P, "openh264"));
                    break;
                }
            }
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
            video.set_bit_rate(bit_rate);
            // MediaCodec gets its header in-band instead: for a global one
            // FFmpeg encodes a dummy frame and flushes, and some encoders
            // (Samsung's Exynos) emit nothing after that flush, which spins
            // FFmpeg's encode loop forever. The MP4 muxer takes the SPS/PPS
            // from the first packet.
            if global_header && name != "h264_mediacodec" {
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
                opened = Some((VideoEncoder::Ffmpeg(encoder), Some(codec), pixel, name));
                break;
            }
        }
        let (video, video_codec, pixel, video_encoder_name) =
            opened.ok_or(ffmpeg::Error::EncoderNotFound)?;
        let video_stream = {
            let mut stream = output.add_stream(video_codec)?;
            stream.set_time_base(Rational(1, fps));
            match &video {
                VideoEncoder::Ffmpeg(video) => stream.set_parameters(video),
                // The muxer takes the SPS/PPS from the first packet.
                #[cfg(target_os = "linux")]
                VideoEncoder::OpenH264(..) => unsafe {
                    // SAFETY: the stream's own parameters, just allocated.
                    let parameters = (*stream.as_mut_ptr()).codecpar;
                    (*parameters).codec_type = ffmpeg::ffi::AVMediaType::AVMEDIA_TYPE_VIDEO;
                    (*parameters).codec_id = ffmpeg::ffi::AVCodecID::AV_CODEC_ID_H264;
                    (*parameters).width = width as i32;
                    (*parameters).height = height as i32;
                    (*parameters).bit_rate = bit_rate as i64;
                },
            }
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
            size: (width, height),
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
        self.size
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
        let index = self.frame_index;
        frame.set_pts(Some(index));
        self.frame_index += 1;
        match &mut self.video {
            VideoEncoder::Ffmpeg(video) => video.send_frame(&frame)?,
            #[cfg(target_os = "linux")]
            VideoEncoder::OpenH264(encoder, time_base) => {
                use openh264::encoder::FrameType;
                let (w, h) = (width as usize, height as usize);
                let strides = (frame.stride(0), frame.stride(1), frame.stride(2));
                let yuv = openh264::formats::YUVSlices::new(
                    (
                        &frame.data(0)[..strides.0 * h],
                        &frame.data(1)[..strides.1 * (h / 2)],
                        &frame.data(2)[..strides.2 * (h / 2)],
                    ),
                    (w, h),
                    strides,
                );
                let time = openh264::Timestamp::from_millis(
                    (index as f64 * f64::from(*time_base) * 1000.0).round() as u64,
                );
                let bits = encoder.encode_at(&yuv, time).map_err(|error| {
                    eprintln!("OpenH264: {error}");
                    ffmpeg::Error::External
                })?;
                let data = bits.to_vec();
                if data.is_empty() {
                    return Ok(());
                }
                let mut packet = ffmpeg::Packet::copy(&data);
                if matches!(bits.frame_type(), FrameType::IDR | FrameType::I) {
                    packet.set_flags(ffmpeg::packet::Flags::KEY);
                }
                packet.set_pts(Some(index));
                packet.set_dts(Some(index));
                packet.set_duration(1);
                packet.set_stream(self.video_stream);
                packet.rescale_ts(*time_base, self.video_time_base);
                packet.write_interleaved(&mut self.output)?;
            }
        }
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
        #[allow(irrefutable_let_patterns)]
        let VideoEncoder::Ffmpeg(video) = &mut self.video else {
            return Ok(());
        };
        let mut packet = ffmpeg::Packet::empty();
        while video.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.video_stream);
            packet.rescale_ts(video.time_base(), self.video_time_base);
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
        #[allow(irrefutable_let_patterns)]
        if let VideoEncoder::Ffmpeg(video) = &mut self.video {
            video.send_eof()?;
        }
        self.drain_video()?;
        self.audio.send_eof()?;
        self.drain_audio()?;
        self.output.write_trailer()
    }
}
