//! H.264 on Linux. There is no system encoder to count on, so the first
//! export fetches Cisco's OpenH264 build (about 1 MB) from Cisco. It has to
//! come from them, separately from the app, for Cisco's patent licence to
//! cover it. Without it exports still work, as MPEG-4 Part 2.

use std::io::Read;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

/// To show wherever the codec is used, as Cisco's licence asks.
pub const NOTICE: &str = "OpenH264 Video Codec provided by Cisco Systems, Inc.";

#[cfg(target_arch = "x86_64")]
const LIBRARY: (&str, &str) = (
    "libopenh264-2.6.0-linux64.8.so",
    "2f0cde7c6a6abcf5cae76942894ea42897fa677bce4ed6c91a24dd1b041d5f04",
);
#[cfg(target_arch = "aarch64")]
const LIBRARY: (&str, &str) = (
    "libopenh264-2.6.0-linux-arm64.8.so",
    "12e7b33623667cdab0e575170c147b1b36eadb77d0d2aa7ceb5afd3e58902140",
);

/// Generous: the library is about 1.5 MB unpacked.
const MAX_SIZE: u64 = 32 << 20;

fn library_file() -> PathBuf {
    crate::paths::app_data_dir().join("codecs").join(LIBRARY.0)
}

fn is_genuine(bytes: &[u8]) -> bool {
    let digest: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    digest == LIBRARY.1
}

/// Makes the codec available to the encoder, downloading it if needed.
pub fn prepare() -> Result<(), String> {
    let path = library_file();
    if !std::fs::read(&path).is_ok_and(|bytes| is_genuine(&bytes)) {
        download(&path)?;
    }
    media::set_openh264(&path);
    Ok(())
}

fn download(path: &std::path::Path) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("Could not download the H.264 codec: {error}");
    let url = format!("http://ciscobinary.openh264.org/{}.bz2", LIBRARY.0);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let response = agent.get(&url).call().map_err(|error| failed(&error))?;
    let mut bytes = Vec::new();
    bzip2::read::BzDecoder::new(response.into_body().into_reader())
        .take(MAX_SIZE)
        .read_to_end(&mut bytes)
        .map_err(|error| failed(&error))?;
    // Cisco serves it over plain HTTP: the checksum is what vouches for it.
    if !is_genuine(&bytes) {
        return Err(failed(&"checksum mismatch"));
    }
    std::fs::create_dir_all(path.parent().expect("codecs dir")).map_err(|error| failed(&error))?;
    let partial = path.with_extension("part");
    std::fs::write(&partial, &bytes).map_err(|error| failed(&error))?;
    std::fs::rename(&partial, path).map_err(|error| failed(&error))
}
