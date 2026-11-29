//! Decodes video frames off the UI thread. Requests pile up while one is
//! decoding; only the newest is served, so scrubbing never falls behind.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::RenderImage;
use media::{VideoDecoder, VideoFrame};

/// Largest frame the preview decodes.
const PREVIEW_SIZE: (u32, u32) = (1280, 720);
/// Open decoders kept around, one per file.
const MAX_DECODERS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameRequest {
    pub path: PathBuf,
    /// Seconds into the file.
    pub time: f64,
}

pub(crate) struct FrameServer {
    requests: flume::Sender<FrameRequest>,
}

impl FrameServer {
    pub(crate) fn start() -> (Self, flume::Receiver<(FrameRequest, Option<VideoFrame>)>) {
        let (requests, incoming) = flume::unbounded::<FrameRequest>();
        let (results, frames) = flume::unbounded();
        std::thread::Builder::new()
            .name("video-frames".into())
            .spawn(move || {
                let mut decoders: HashMap<PathBuf, VideoDecoder> = HashMap::new();
                while let Ok(mut request) = incoming.recv() {
                    while let Ok(newer) = incoming.try_recv() {
                        request = newer;
                    }
                    if !decoders.contains_key(&request.path) {
                        if decoders.len() >= MAX_DECODERS {
                            decoders.clear();
                        }
                        if let Ok(decoder) =
                            VideoDecoder::open(&request.path, PREVIEW_SIZE.0, PREVIEW_SIZE.1)
                        {
                            decoders.insert(request.path.clone(), decoder);
                        }
                    }
                    let frame = decoders
                        .get_mut(&request.path)
                        .and_then(|decoder| decoder.frame_at(request.time).ok().flatten());
                    if results.send((request, frame)).is_err() {
                        break;
                    }
                }
            })
            .expect("failed to start the video frame thread");
        (Self { requests }, frames)
    }

    pub(crate) fn request(&self, request: FrameRequest) {
        let _ = self.requests.send(request);
    }
}

pub(crate) fn to_render_image(frame: VideoFrame) -> Arc<RenderImage> {
    // GPUI wants BGRA, which is what the decoder gives; the buffer's
    // nominal Rgba type is only a container here.
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)
        .expect("frame buffer matches its size");
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}
