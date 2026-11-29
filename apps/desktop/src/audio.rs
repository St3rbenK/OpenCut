//! Plays the video track's sound. One output stream stays open for the
//! whole session on its own thread; playback fills its queue from a decoder
//! thread that walks the track's clips in order.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::video_track::AudioSegment;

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

    pub(crate) fn play(&self, plan: Vec<AudioSegment>) {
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

/// Decodes the plan into the queue, staying about half a second ahead.
fn feed(shared: Arc<Shared>, generation: u64, rate: u32, plan: Vec<AudioSegment>) {
    let ahead = rate as usize; // stereo samples in half a second
    let current = || shared.generation.load(Ordering::SeqCst) == generation;
    let push = |samples: &[f32]| -> bool {
        loop {
            if !current() {
                return false;
            }
            if shared.queue.lock().unwrap().len() < ahead {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        shared.queue.lock().unwrap().extend(samples.iter().copied());
        true
    };

    for segment in plan {
        let mut remaining = (segment.duration * rate as f64) as usize * 2;
        let mut decoder = segment
            .has_audio
            .then(|| media::AudioDecoder::open(&segment.path, rate).ok())
            .flatten()
            .and_then(|mut decoder| {
                decoder.seek(segment.source_start).ok()?;
                Some(decoder)
            });
        while remaining > 0 {
            let chunk = match decoder.as_mut().map(|d| d.next_samples()) {
                Some(Ok(Some(samples))) => samples,
                // No sound here (or the file ended early): keep time with silence.
                _ => {
                    decoder = None;
                    vec![0.0; remaining.min(4096)]
                }
            };
            let take = chunk.len().min(remaining);
            if !push(&chunk[..take]) {
                return;
            }
            remaining -= take;
        }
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
