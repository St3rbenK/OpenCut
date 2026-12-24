//! Pictures along a video, read on a thread and handed over one by one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use editor::video_track::MediaId;
use media::VideoFrame;

use crate::session::Bridge;

/// Most pictures read of one video.
const MAX_PICTURES: f64 = 160.0;

pub struct Filmstrip {
    /// Seconds between pictures.
    pub step: f64,
    pictures: flume::Receiver<(usize, VideoFrame)>,
    cancel: Arc<AtomicBool>,
}

impl Filmstrip {
    pub fn start(bridge: &Bridge, media: MediaId, height: u32) -> Option<Self> {
        let (path, info) = bridge.media(media)?;
        info.video?;
        let step = (info.duration / MAX_PICTURES).max(1.0);
        let count = (info.duration / step).ceil().max(1.0) as usize;
        let times: Vec<f64> = (0..count).map(|index| index as f64 * step).collect();
        let cancel = Arc::new(AtomicBool::new(false));
        // A few ahead: the rest would only wait in memory.
        let (sender, pictures) = flume::bounded(4);
        let stop = cancel.clone();
        let reading = move || {
            let _ = editor::filmstrip::filmstrip(&path, &times, height, &stop, |index, frame| {
                if sender.send((index, frame)).is_err() {
                    stop.store(true, Ordering::SeqCst);
                }
            });
        };
        std::thread::Builder::new().name("filmstrip".into()).spawn(reading).ok()?;
        Some(Self { step, pictures, cancel })
    }

    /// Waits for the next one: its place, width, height and RGBA.
    pub fn next(&self) -> Option<(usize, u32, u32, Vec<u8>)> {
        let (index, frame) = self.pictures.recv().ok()?;
        let mut pixels = frame.bgra;
        crate::session::to_rgba(&mut pixels);
        Some((index, frame.width, frame.height, pixels))
    }
}

impl Drop for Filmstrip {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}
