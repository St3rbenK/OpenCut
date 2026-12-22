//! Plays the video track's sound. One output stream stays open for the
//! whole session on its own thread; playback fills its queue from a decoder
//! thread that walks the track's clips in order.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use editor::mixer::TrackAudio;
use editor::video_track::AudioSource;

// The sound card's other direction: voice-overs. Its UI comes separately.
#[allow(dead_code)]
#[path = "recorder.rs"]
pub(crate) mod recorder;

/// How far the meter falls each second once the sound gets quieter.
const METER_FALL: f32 = 0.05;

struct Shared {
    /// Interleaved stereo samples waiting to be played.
    queue: Mutex<VecDeque<f32>>,
    /// Bumped on every play and stop, so stale decoder threads quit.
    generation: AtomicU64,
    /// The left and right levels being heard, as f32 bits.
    levels: [AtomicU32; 2],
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
            levels: Default::default(),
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

    /// The left and right peak levels (0..1) of what is being heard now,
    /// for a meter: up at once, then falling smoothly. Zero when silent.
    #[allow(dead_code)]
    pub(crate) fn levels(&self) -> (f32, f32) {
        let level = |side: &AtomicU32| f32::from_bits(side.load(Ordering::Relaxed));
        let (left, right) = (level(&self.shared.levels[0]), level(&self.shared.levels[1]));
        // Far below what a meter shows, call it silence.
        let shown = |level: f32| if level < 1e-3 { 0.0 } else { level };
        (shown(left), shown(right))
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
        // Asked again with the queue held: stopping empties it, and nothing
        // from before may follow.
        let mut queue = shared.queue.lock().unwrap();
        if shared.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        queue.extend(chunk);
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
    let rate = config.sample_rate.0 as f32;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let fall = METER_FALL.powf((data.len() / channels) as f32 / rate);
                let mut peaks = shared.levels.each_ref().map(|side| f32::from_bits(side.load(Ordering::Relaxed)) * fall);
                let mut queue = shared.queue.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let left = queue.pop_front().unwrap_or(0.0);
                    let right = queue.pop_front().unwrap_or(0.0);
                    peaks = [peaks[0].max(left.abs()), peaks[1].max(right.abs())];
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
                for (side, peak) in shared.levels.iter().zip(peaks) {
                    side.store(peak.to_bits(), Ordering::Relaxed);
                }
            },
            |error| eprintln!("audio output error: {error}"),
            None,
        )
        .ok()
}
