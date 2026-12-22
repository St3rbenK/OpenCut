//! Automatic captions: the timeline's sound, transcribed on this machine by
//! whisper.cpp. The speech model is downloaded once, on first use, from a
//! pinned upload and checked against its SHA-256.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::mixer::TrackAudio;
use crate::video_track::AudioSource;

/// Whisper listens at 16 kHz.
const SAMPLE_RATE: u32 = 16_000;
/// Longest caption, in characters, before whisper starts a new one.
const MAX_CAPTION_CHARS: i32 = 42;

/// The models' home: an exact revision, so the checksums never go stale.
const MODEL_BASE_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

/// The language spoken, or automatic detection. Every model knows all of
/// them, so picking another language never needs a download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    /// Whisper's code, or "auto".
    code: &'static str,
    name: &'static str,
}

impl Language {
    pub const AUTO: Self = Self { code: "auto", name: "Auto" };

    /// Common languages, named in their own language.
    pub const ALL: [Self; 31] = [
        Self::AUTO,
        Self { code: "pt", name: "Português" },
        Self { code: "en", name: "English" },
        Self { code: "es", name: "Español" },
        Self { code: "fr", name: "Français" },
        Self { code: "de", name: "Deutsch" },
        Self { code: "it", name: "Italiano" },
        Self { code: "nl", name: "Nederlands" },
        Self { code: "pl", name: "Polski" },
        Self { code: "ru", name: "Русский" },
        Self { code: "uk", name: "Українська" },
        Self { code: "tr", name: "Türkçe" },
        Self { code: "ar", name: "العربية" },
        Self { code: "he", name: "עברית" },
        Self { code: "hi", name: "हिन्दी" },
        Self { code: "ja", name: "日本語" },
        Self { code: "ko", name: "한국어" },
        Self { code: "zh", name: "中文" },
        Self { code: "id", name: "Bahasa Indonesia" },
        Self { code: "vi", name: "Tiếng Việt" },
        Self { code: "th", name: "ไทย" },
        Self { code: "sv", name: "Svenska" },
        Self { code: "da", name: "Dansk" },
        Self { code: "no", name: "Norsk" },
        Self { code: "fi", name: "Suomi" },
        Self { code: "cs", name: "Čeština" },
        Self { code: "el", name: "Ελληνικά" },
        Self { code: "ro", name: "Română" },
        Self { code: "hu", name: "Magyar" },
        Self { code: "ca", name: "Català" },
        Self { code: "gl", name: "Galego" },
    ];

    pub fn label(self) -> &'static str {
        self.name
    }

    /// Whisper's code ("pt", "en", … or "auto").
    pub fn code_str(self) -> &'static str {
        self.code
    }

    /// The language with this code, or automatic.
    pub fn from_code(code: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.code == code).unwrap_or(Self::AUTO)
    }

    fn code(self) -> &'static str {
        self.code
    }

    /// The computer's language when it is in the list, else automatic.
    pub fn from_system() -> Self {
        let locale = sys_locale::get_locale().unwrap_or_default().to_lowercase();
        let prefix = locale.split(['-', '_']).next().unwrap_or_default();
        Self::ALL
            .into_iter()
            .skip(1)
            .find(|language| language.code == prefix)
            .unwrap_or(Self::AUTO)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Fast,
    Better,
    Best,
}

struct Model {
    file: &'static str,
    size: u64,
    sha256: &'static str,
}

impl Quality {
    fn model(self) -> Model {
        match self {
            // Both multilingual, 8-bit quantized.
            Self::Fast => Model {
                file: "ggml-base-q8_0.bin",
                size: 81_768_585,
                sha256: "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9",
            },
            Self::Better => Model {
                file: "ggml-small-q8_0.bin",
                size: 264_464_607,
                sha256: "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f",
            },
            // Medium, 5-bit: the most accurate, and the slowest.
            Self::Best => Model {
                file: "ggml-medium-q5_0.bin",
                size: 539_212_467,
                sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
            },
        }
    }

    pub const ALL: [Self; 3] = [Self::Fast, Self::Better, Self::Best];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Faster",
            Self::Better => "Better",
            Self::Best => "Best",
        }
    }

    /// The download size in MB, for the prompt.
    pub fn megabytes(self) -> u64 {
        self.model().size / 1_000_000
    }

    pub fn is_downloaded(self) -> bool {
        let model = self.model();
        model_path(&model).metadata().is_ok_and(|meta| meta.len() == model.size)
    }
}

/// Where downloaded models live, in the app data folder.
fn models_dir() -> PathBuf {
    crate::paths::app_data_dir().join("models")
}

fn model_path(model: &Model) -> PathBuf {
    models_dir().join(model.file)
}

pub enum Event {
    Downloading(f32),
    Reading,
    Transcribing(f32),
    Done(Vec<(f64, f64, String)>),
    Failed(String),
}

/// Downloads a model without transcribing anything.
pub fn spawn_download(quality: Quality, cancel: Arc<AtomicBool>) -> flume::Receiver<Event> {
    let (events, receiver) = flume::unbounded();
    std::thread::Builder::new()
        .name("model-download".into())
        .spawn(move || {
            let model = quality.model();
            let result = if quality.is_downloaded() {
                Ok(())
            } else {
                download(&model, &model_path(&model), &cancel, &events)
            };
            let _ = events.send(match result {
                Ok(()) => Event::Done(Vec::new()),
                Err(error) => Event::Failed(error),
            });
        })
        .expect("failed to start the model download thread");
    receiver
}

pub fn spawn(
    plan: Vec<AudioSource>,
    duration: f64,
    quality: Quality,
    language: Language,
    cancel: Arc<AtomicBool>,
) -> flume::Receiver<Event> {
    let (events, receiver) = flume::unbounded();
    std::thread::Builder::new()
        .name("auto-captions".into())
        .spawn(move || {
            let result = run(plan, duration, quality, language, &cancel, &events);
            let _ = events.send(match result {
                Ok(cues) => Event::Done(cues),
                Err(error) => Event::Failed(error),
            });
        })
        .expect("failed to start the auto-caption thread");
    receiver
}

fn run(
    plan: Vec<AudioSource>,
    duration: f64,
    quality: Quality,
    language: Language,
    cancel: &Arc<AtomicBool>,
    events: &flume::Sender<Event>,
) -> Result<Vec<(f64, f64, String)>, String> {
    if !plan.iter().any(|segment| segment.has_audio) {
        return Err("No sound on the timeline to transcribe".into());
    }
    let model = quality.model();
    let path = model_path(&model);
    if !quality.is_downloaded() {
        download(&model, &path, cancel, events)?;
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }

    let _ = events.send(Event::Reading);
    let samples = timeline_audio(plan, duration, cancel)?;
    transcribe(&path, &samples, language, cancel, events)
}

fn download(
    model: &Model,
    path: &std::path::Path,
    cancel: &AtomicBool,
    events: &flume::Sender<Event>,
) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().expect("models dir"))
        .map_err(|error| format!("Could not create the models folder: {error}"))?;
    let partial = path.with_extension("part");
    let url = format!("{MODEL_BASE_URL}/{}", model.file);
    let response = ureq::get(&url)
        .call()
        .map_err(|error| format!("Could not download the speech model: {error}"))?;
    let mut reader = response.into_body().into_reader();
    let mut file = std::fs::File::create(&partial)
        .map_err(|error| format!("Could not save the speech model: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut received: u64 = 0;
    let mut last_report = 0;
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = std::fs::remove_file(&partial);
            return Err("Cancelled".into());
        }
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("Download interrupted: {error}"))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        file.write_all(&buffer[..count])
            .map_err(|error| format!("Could not save the speech model: {error}"))?;
        received += count as u64;
        if received - last_report > 1 << 20 {
            last_report = received;
            let _ = events.send(Event::Downloading(received as f32 / model.size as f32));
        }
    }
    drop(file);
    let digest = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if digest != model.sha256 {
        let _ = std::fs::remove_file(&partial);
        return Err("The downloaded speech model is damaged (checksum mismatch); try again".into());
    }
    std::fs::rename(&partial, path).map_err(|error| format!("Could not save the speech model: {error}"))
}

/// The timeline's sound as whisper wants it: mono, 16 kHz.
fn timeline_audio(plan: Vec<AudioSource>, duration: f64, cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    // A robot is harder to understand than the person behind it.
    let plan = plan
        .into_iter()
        .map(|source| AudioSource { sound: source.sound.plain_speech(), ..source })
        .collect();
    let mut track = TrackAudio::new(plan, SAMPLE_RATE);
    let mut mono = Vec::with_capacity((duration * SAMPLE_RATE as f64) as usize + SAMPLE_RATE as usize);
    while let Some(chunk) = track.next_chunk() {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        mono.extend(chunk.chunks_exact(2).map(|pair| (pair[0] + pair[1]) * 0.5));
    }
    Ok(mono)
}

fn transcribe(
    model: &std::path::Path,
    samples: &[f32],
    language: Language,
    cancel: &Arc<AtomicBool>,
    events: &flume::Sender<Event>,
) -> Result<Vec<(f64, f64, String)>, String> {
    let context = WhisperContext::new_with_params(
        model,
        WhisperContextParameters::default(),
    )
    .map_err(|error| format!("Could not load the speech model: {error}"))?;
    let mut state = context
        .create_state()
        .map_err(|error| format!("Could not start speech recognition: {error}"))?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(language.code()));
    params.set_n_threads(
        std::thread::available_parallelism()
            .map_or(4, |count| count.get().min(8)) as i32,
    );
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    // Short, caption-sized lines, broken between words.
    params.set_token_timestamps(true);
    params.set_max_len(MAX_CAPTION_CHARS);
    params.set_split_on_word(true);
    let progress = events.clone();
    params.set_progress_callback_safe(move |percent: i32| {
        let _ = progress.send(Event::Transcribing(percent as f32 / 100.0));
    });
    // whisper.cpp asks this between steps; `true` stops it. (Registered by
    // hand: whisper-rs 0.16's safe wrapper calls the closure through the
    // wrong type and aborts at random.)
    unsafe extern "C" fn should_abort(flag: *mut std::ffi::c_void) -> bool {
        // SAFETY: the pointer is the `AtomicBool` below, alive until `full` returns.
        unsafe { &*(flag as *const AtomicBool) }.load(Ordering::SeqCst)
    }
    // SAFETY: `cancel` outlives the `state.full` call that uses it.
    unsafe {
        params.set_abort_callback(Some(should_abort));
        params.set_abort_callback_user_data(Arc::as_ptr(cancel) as *mut std::ffi::c_void);
    }

    let _ = events.send(Event::Transcribing(0.0));
    state
        .full(params, samples)
        .map_err(|error| {
            if cancel.load(Ordering::SeqCst) {
                "Cancelled".to_string()
            } else {
                format!("Speech recognition failed: {error}")
            }
        })?;

    let mut cues = Vec::new();
    for segment in state.as_iter() {
        let text = segment.to_str_lossy().map(|text| text.trim().to_string()).unwrap_or_default();
        // Whisper marks non-speech like "[Music]" or "(applause)".
        let marker = (text.starts_with('[') && text.ends_with(']'))
            || (text.starts_with('(') && text.ends_with(')'));
        if text.is_empty() || marker {
            continue;
        }
        // Timestamps are in hundredths of a second.
        let start = segment.start_timestamp() as f64 / 100.0;
        let end = (segment.end_timestamp() as f64 / 100.0).max(start + 0.3);
        cues.push((start, end, text));
    }
    Ok(cues)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads the fast model (82 MB) and transcribes a speech clip, so
    /// it only runs on request:
    /// `OPENCUT_SPEECH_FIXTURE=clip.mp4 cargo test -- --ignored transcribes`.
    #[test]
    #[ignore]
    fn transcribes_speech_from_the_timeline() {
        let Some(path) = std::env::var_os("OPENCUT_SPEECH_FIXTURE").map(PathBuf::from) else {
            panic!("set OPENCUT_SPEECH_FIXTURE to a video or audio file with speech");
        };
        let info = media::probe(&path).unwrap();
        let duration = info.duration;
        let plan = vec![AudioSource {
            path,
            has_audio: true,
            start: 0.0,
            source_start: 0.0,
            duration,
            volume: 1.0,
            speed: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            clip_offset: 0.0,
            clip_length: duration,
            duck: false,
            sound: Default::default(),
        }];
        let events = spawn(
            plan,
            duration,
            // OPENCUT_SPEECH_QUALITY=better tries the larger model.
            if std::env::var("OPENCUT_SPEECH_QUALITY").as_deref() == Ok("better") {
                Quality::Better
            } else {
                Quality::Fast
            },
            Language::ALL[1],
            Arc::new(AtomicBool::new(false)),
        );
        let cues = loop {
            match events.recv().unwrap() {
                Event::Done(cues) => break cues,
                Event::Failed(error) => panic!("{error}"),
                _ => {}
            }
        };
        for (start, end, text) in &cues {
            eprintln!("{start:6.2} → {end:6.2}  {text}");
        }
        assert!(!cues.is_empty());
        let all = cues.iter().map(|(_, _, text)| text.to_lowercase()).collect::<Vec<_>>().join(" ");
        assert!(all.contains("legenda") || all.contains("teste"), "{all}");
        assert!(cues.windows(2).all(|pair| pair[0].0 <= pair[1].0), "in time order");
        assert!(cues.iter().all(|(start, end, _)| start < end && *end <= duration + 1.0));
    }

    /// Only the chosen track is heard, and the captions land where it sits
    /// on the timeline. Same fixture variable as above.
    #[test]
    #[ignore]
    fn transcribes_one_track_in_timeline_time() {
        use crate::video_track::{CaptionSource, LaneKind, VideoTrack};
        let Some(speech) = std::env::var_os("OPENCUT_SPEECH_FIXTURE").map(PathBuf::from) else {
            panic!("set OPENCUT_SPEECH_FIXTURE to a video or audio file with speech");
        };
        let tone = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures/rgb-3s.mp4");
        let mut video = VideoTrack::default();
        let main = video.add_media(tone.clone(), media::probe(&tone).unwrap());
        video.append(main);
        let voice = video.add_media(speech.clone(), media::probe(&speech).unwrap());
        video.add_to_lane(LaneKind::Audio, voice, 3.0).unwrap();
        let lane = video.lanes()[0].id;

        let plan = video.transcription_plan(CaptionSource::Lane(lane)).unwrap();
        assert_eq!(plan.start, 3.0);
        let events = spawn(
            plan.sources,
            plan.end - plan.start,
            Quality::Fast,
            Language::ALL[1],
            Arc::new(AtomicBool::new(false)),
        );
        let cues = loop {
            match events.recv().unwrap() {
                Event::Done(cues) => break cues,
                Event::Failed(error) => panic!("{error}"),
                _ => {}
            }
        };
        let cues: Vec<_> = cues.into_iter().map(|(a, b, t)| (a + plan.start, b + plan.start, t)).collect();
        for (start, end, text) in &cues {
            eprintln!("{start:6.2} → {end:6.2}  {text}");
        }
        assert!(cues[0].0 >= 3.0, "captions start where the track does");
        let all = cues.iter().map(|c| c.2.to_lowercase()).collect::<Vec<_>>().join(" ");
        assert!(all.contains("legenda") || all.contains("teste"), "{all}");
    }
}
