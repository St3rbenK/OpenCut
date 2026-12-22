//! Photos as media: read whole, turned upright, and handed to the decoder
//! as one BGRA frame that never ends.

use std::path::Path;

use ffmpeg_next as ffmpeg;
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::Error;

/// How long a photo shows when first added, in seconds.
pub const STILL_DURATION: f64 = 5.0;

/// Whether `path` is a photo this crate reads (by its extension).
pub fn is_still(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["png", "jpg", "jpeg", "webp", "bmp"].iter().any(|known| ext.eq_ignore_ascii_case(known))
    })
}

fn failed(error: image::ImageError) -> Error {
    match error {
        image::ImageError::IoError(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Error::Other { errno: ffmpeg::ffi::ENOENT }
        }
        _ => Error::InvalidData,
    }
}

fn reader(path: &Path) -> Result<impl ImageDecoder, Error> {
    ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| failed(error.into()))?
        .into_decoder()
        .map_err(failed)
}

/// The photo's size as shown.
pub(crate) fn dimensions(path: &Path) -> Result<(u32, u32), Error> {
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let mut decoder = reader(path)?;
    let (width, height) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().map_err(failed)?,
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH
    );
    Ok(if turned { (height, width) } else { (width, height) })
}

/// The photo as a BGRA frame with premultiplied alpha, so scaling and
/// blending leave no dark rims around transparent logos.
pub(crate) fn load(path: &Path) -> Result<ffmpeg::frame::Video, Error> {
    let mut decoder = reader(path)?;
    let orientation = decoder.orientation().map_err(failed)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(failed)?;
    picture.apply_orientation(orientation);
    let picture = picture.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut frame = ffmpeg::frame::Video::new(ffmpeg::format::Pixel::BGRA, width, height);
    let stride = frame.stride(0);
    let data = frame.data_mut(0);
    for (y, row) in picture.rows().enumerate() {
        for (pixel, out) in row.zip(data[y * stride..].chunks_exact_mut(4)) {
            let [r, g, b, a] = pixel.0;
            let scale = |value: u8| ((value as u32 * a as u32 + 127) / 255) as u8;
            out.copy_from_slice(&[scale(b), scale(g), scale(r), a]);
        }
    }
    Ok(frame)
}
