//! Renders preview frames off the UI thread. Requests pile up while one is
//! rendering; only the newest is served, so scrubbing never falls behind.

use std::sync::Arc;

use gpui::RenderImage;
use media::VideoFrame;

use crate::render::Decoders;
use crate::video_track::{FramePlan, Overlay};

/// Largest frame the preview renders.
pub(crate) const PREVIEW_SIZE: (u32, u32) = (1280, 720);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameRequest {
    pub plan: FramePlan,
    pub overlays: Vec<Overlay>,
    /// Canvas size, fit to the project's shape.
    pub size: (u32, u32),
}

pub(crate) struct FrameServer {
    requests: flume::Sender<FrameRequest>,
}

impl FrameServer {
    pub(crate) fn start() -> (Self, flume::Receiver<(FrameRequest, VideoFrame)>) {
        let (requests, incoming) = flume::unbounded::<FrameRequest>();
        let (results, frames) = flume::unbounded();
        std::thread::Builder::new()
            .name("video-frames".into())
            .spawn(move || {
                let mut decoders: Option<Decoders> = None;
                while let Ok(mut request) = incoming.recv() {
                    while let Ok(newer) = incoming.try_recv() {
                        request = newer;
                    }
                    let (width, height) = request.size;
                    if decoders.as_ref().is_none_or(|d| d.size() != request.size) {
                        decoders = Some(Decoders::new(request.size, true));
                    }
                    let bgra = decoders.as_mut().expect("just made").render_with(&request.plan, &request.overlays);
                    let frame = VideoFrame {
                        width,
                        height,
                        bgra,
                        time: 0.0,
                    };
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

/// The preview canvas: the project's shape, fit in [`PREVIEW_SIZE`].
pub(crate) fn preview_size(output: (u32, u32)) -> (u32, u32) {
    let scale = (PREVIEW_SIZE.0 as f64 / output.0 as f64)
        .min(PREVIEW_SIZE.1 as f64 / output.1 as f64)
        .min(1.0);
    (
        ((output.0 as f64 * scale) as u32).max(2) & !1,
        ((output.1 as f64 * scale) as u32).max(2) & !1,
    )
}

pub(crate) fn to_render_image(frame: VideoFrame) -> Arc<RenderImage> {
    // GPUI wants BGRA, which is what the decoder gives; the buffer's
    // nominal Rgba type is only a container here.
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)
        .expect("frame buffer matches its size");
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}
