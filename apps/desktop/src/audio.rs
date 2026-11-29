//! Plays the video track's sound. One output stream stays open for the
//! whole session on its own thread; playback fills its queue from a decoder
//! thread that walks the track's clips in order.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::video_track::AudioSource;

struct Shared {
    /// Interleaved stereo samples waiting to be played.
    queue: Mutex<VecDeque<f32>>,
    /// Bumped on every play and stop, so stale decoder threads quit.
    generation: AtomicU64,
}

pub(crate) struct AudioPlayer {
    shared: Arc<Shared>,
    /// Output sample rate, or `None` when there is no output device.
    rate: Option<u32>,
}

impl AudioPlayer {
    pub(crate) fn new() -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            generation: AtomicU64::new(0),
        });
        let (ready, rate) = std::sync::mpsc::channel();
        let output = shared.clone();
        let _ = std::thread::Builder::new()
            .name("audio-output".into())
            .spawn(move || {
                // The stream must stay on the thread that made it.
                match open_output(output) {
                    Some((stream, rate)) => {
                        let _ = ready.send(Some(rate));
                        loop {
                            std::thread::park();
                            let _ = &stream;
                        }
                    }
                    None => {
                        let _ = ready.send(None);
                    }
                }
            });
        let rate = rate.recv_timeout(Duration::from_secs(5)).ok().flatten();
        Self { shared, rate }
    }

    pub(crate) fn stop(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.queue.lock().unwrap().clear();
    }

    pub(crate) fn play(&self, plan: Vec<AudioSource>) {
        self.stop();
        let Some(rate) = self.rate else {
            return;
        };
        let generation = self.shared.generation.load(Ordering::SeqCst);
        let shared = self.shared.clone();
        let _ = std::thread::Builder::new()
            .name("audio-decode".into())
            .spawn(move || feed(shared, generation, rate, plan));
    }
}

/// Frames (stereo sample pairs) mixed per chunk.
const CHUNK_FRAMES: u64 = 2048;

/// One source while mixing: where it sits, in frames, and its decoder.
struct Voice {
    source: AudioSource,
    start: u64,
    end: u64,
    decoder: Option<media::AudioDecoder>,
    opened: bool,
    /// Decoded samples not mixed yet (interleaved stereo).
    pending: VecDeque<f32>,
}

/// Mixes every sound on the timeline: each source decoded from its place
/// in time, scaled by its volume, and summed. Silence where nothing plays.
pub(crate) struct TrackAudio {
    rate: u32,
    voices: Vec<Voice>,
    /// Frames mixed so far.
    position: u64,
    end: u64,
}

impl TrackAudio {
    pub(crate) fn new(plan: Vec<AudioSource>, rate: u32) -> Self {
        let frames = |seconds: f64| (seconds.max(0.0) * rate as f64).round() as u64;
        let voices: Vec<Voice> = plan
            .into_iter()
            .map(|source| {
                let start = frames(source.start);
                let end = start + frames(source.duration);
                Voice {
                    source,
                    start,
                    end,
                    decoder: None,
                    opened: false,
                    pending: VecDeque::new(),
                }
            })
            .collect();
        let end = voices.iter().map(|voice| voice.end).max().unwrap_or(0);
        Self {
            rate,
            voices,
            position: 0,
            end,
        }
    }

    /// The next stretch of interleaved stereo samples, or `None` at the end.
    pub(crate) fn next_chunk(&mut self) -> Option<Vec<f32>> {
        if self.position >= self.end {
            return None;
        }
        let from = self.position;
        let to = (from + CHUNK_FRAMES).min(self.end);
        let mut mix = vec![0.0f32; ((to - from) * 2) as usize];
        for voice in &mut self.voices {
            if voice.end <= from || voice.start >= to || !voice.source.has_audio {
                continue;
            }
            let begin = voice.start.max(from);
            let finish = voice.end.min(to);
            if !voice.opened {
                voice.opened = true;
                // Joining partway (playback started inside this clip).
                let skip = (begin - voice.start) as f64 / self.rate as f64;
                voice.decoder = media::AudioDecoder::open(&voice.source.path, self.rate)
                    .ok()
                    .and_then(|mut decoder| {
                        decoder.seek(voice.source.source_start + skip).ok()?;
                        Some(decoder)
                    });
            }
            let wanted = ((finish - begin) * 2) as usize;
            while voice.pending.len() < wanted {
                match voice.decoder.as_mut().map(|decoder| decoder.next_samples()) {
                    Some(Ok(Some(samples))) => voice.pending.extend(samples),
                    // The file ended early or can't be read: silence.
                    _ => {
                        voice.decoder = None;
                        voice.pending.resize(wanted, 0.0);
                    }
                }
            }
            let offset = ((begin - from) * 2) as usize;
            let volume = voice.source.volume;
            for (slot, sample) in mix[offset..offset + wanted].iter_mut().zip(voice.pending.drain(..wanted)) {
                *slot += sample * volume;
            }
            if voice.end <= to {
                voice.decoder = None;
                voice.pending = VecDeque::new();
            }
        }
        for sample in &mut mix {
            *sample = sample.clamp(-1.0, 1.0);
        }
        self.position = to;
        Some(mix)
    }
}

/// Decodes the plan into the queue, staying about half a second ahead.
fn feed(shared: Arc<Shared>, generation: u64, rate: u32, plan: Vec<AudioSource>) {
    let ahead = rate as usize; // stereo samples in half a second
    let mut track = TrackAudio::new(plan, rate);
    while let Some(chunk) = track.next_chunk() {
        loop {
            if shared.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if shared.queue.lock().unwrap().len() < ahead {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        shared.queue.lock().unwrap().extend(chunk);
    }
}

fn open_output(shared: Arc<Shared>) -> Option<(cpal::Stream, u32)> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate.0;
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, shared),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, shared),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, shared),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, shared),
        _ => None,
    }?;
    stream.play().ok()?;
    Some((stream, rate))
}

fn build<T>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Shared>) -> Option<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let mut queue = shared.queue.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let left = queue.pop_front().unwrap_or(0.0);
                    let right = queue.pop_front().unwrap_or(0.0);
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        let value = match (channels, channel) {
                            (1, _) => (left + right) * 0.5,
                            (_, 0) => left,
                            (_, 1) => right,
                            _ => 0.0,
                        };
                        *sample = T::from_sample(value);
                    }
                }
            },
            |error| eprintln!("audio output error: {error}"),
            None,
        )
        .ok()
}
