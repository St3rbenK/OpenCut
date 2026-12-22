//! JNI entry points for the Android app (`app.opencut.android.Engine`).
//! A session is a boxed `Session` behind a `jlong` handle; playback audio
//! has its own handle so it mixes on the audio thread without holding the
//! session. Panics become error strings instead of taking the app down.

pub mod session;
mod logcat;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use editor::mixer::TrackAudio;
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jbyteArray, jdouble, jfloatArray, jint, jlong, jstring};
use serde_json::json;

use session::Session;

fn session<'a>(handle: jlong) -> &'a Mutex<Session> {
    // SAFETY: handles come from `create` and live until `destroy`.
    unsafe { &*(handle as *const Mutex<Session>) }
}

fn string(env: &mut JNIEnv, value: &JString) -> String {
    env.get_string(value).map(Into::into).unwrap_or_default()
}

fn to_java(env: &mut JNIEnv, value: &str) -> jstring {
    env.new_string(value).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Width and height (little-endian u32s) followed by RGBA pixels.
fn picture(env: &mut JNIEnv, width: u32, height: u32, rgba: &[u8]) -> jbyteArray {
    let mut bytes = Vec::with_capacity(8 + rgba.len());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(rgba);
    env.byte_array_from_slice(&bytes)
        .map(|a| a.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn floats(env: &mut JNIEnv, values: &[f32]) -> jfloatArray {
    let Ok(array) = env.new_float_array(values.len() as i32) else {
        return std::ptr::null_mut();
    };
    let _ = env.set_float_array_region(&array, 0, values);
    array.into_raw()
}

fn guarded<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_init(
    mut env: JNIEnv,
    _: JClass,
    data_dir: JString,
    version: JString,
) {
    let data_dir = string(&mut env, &data_dir);
    let version = string(&mut env, &version);
    editor::paths::set_app_data_dir(data_dir.into());
    editor::set_app_version(&version);
    logcat::route_ffmpeg_log();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_create(_: JNIEnv, _: JClass) -> jlong {
    Box::into_raw(Box::new(Mutex::new(Session::new()))) as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_destroy(_: JNIEnv, _: JClass, handle: jlong) {
    if handle != 0 {
        // SAFETY: made by `create`, destroyed once.
        drop(unsafe { Box::from_raw(handle as *mut Mutex<Session>) });
    }
}

/// Runs a JSON command; returns the timeline state, or `{"error": …}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_command(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    command: JString,
) -> jstring {
    let command = string(&mut env, &command);
    let result = guarded(Err("the engine stopped unexpectedly".to_string()), || {
        session(handle).lock().unwrap().command(&command)
    });
    let out = match result {
        Ok(state) => state.to_string(),
        Err(error) => json!({ "error": error }).to_string(),
    };
    to_java(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_renderFrame(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    time: jdouble,
    max_width: jint,
    max_height: jint,
) -> jbyteArray {
    let frame = guarded(None, || {
        Some(session(handle).lock().unwrap().render_frame(time, max_width as u32, max_height as u32))
    });
    match frame {
        Some((w, h, rgba)) => picture(&mut env, w, h, &rgba),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_thumbnail(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    media: jlong,
    width: jint,
    height: jint,
) -> jbyteArray {
    let picture_data = guarded(None, || {
        session(handle).lock().unwrap().thumbnail(media as u64, width as u32, height as u32)
    });
    match picture_data {
        Some((w, h, rgba)) => picture(&mut env, w, h, &rgba),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_waveform(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    media: jlong,
) -> jfloatArray {
    let peaks = guarded(Vec::new(), || session(handle).lock().unwrap().waveform(media as u64));
    floats(&mut env, &peaks)
}

/// Starts a playback mix from `time`; returns its own handle.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_audioStart(
    _: JNIEnv,
    _: JClass,
    handle: jlong,
    time: jdouble,
    rate: jint,
) -> jlong {
    let plan = session(handle).lock().unwrap().audio_plan(time);
    Box::into_raw(Box::new(TrackAudio::new(plan, rate as u32))) as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_audioNext(
    mut env: JNIEnv,
    _: JClass,
    audio: jlong,
) -> jfloatArray {
    // SAFETY: made by `audioStart`, used from one thread, until `audioStop`.
    let track = unsafe { &mut *(audio as *mut TrackAudio) };
    let chunk = guarded(Vec::new(), || track.next_chunk().unwrap_or_default());
    floats(&mut env, &chunk)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_audioStop(_: JNIEnv, _: JClass, audio: jlong) {
    if audio != 0 {
        // SAFETY: made by `audioStart`, stopped once.
        drop(unsafe { Box::from_raw(audio as *mut TrackAudio) });
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_exportStart(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    path: JString,
    resolution: JString,
    fps: jint,
    quality: JString,
) {
    let (path, resolution, quality) =
        (string(&mut env, &path), string(&mut env, &resolution), string(&mut env, &quality));
    session(handle).lock().unwrap().export_start(&path, &resolution, fps as u32, &quality);
}

/// `{"progress": f, "done": bool, "error": …}`, or "" with no export.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_exportStatus(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
) -> jstring {
    let status = session(handle).lock().unwrap().export_status();
    let out = match status {
        None => String::new(),
        Some((progress, done)) => json!({
            "progress": progress,
            "done": done.is_some(),
            "error": done.and_then(|d| d.err()),
        })
        .to_string(),
    };
    to_java(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_cancelJobs(_: JNIEnv, _: JClass, handle: jlong) {
    session(handle).lock().unwrap().cancel_jobs();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_clearJobs(_: JNIEnv, _: JClass, handle: jlong) {
    let mut session = session(handle).lock().unwrap();
    session.clear_export();
    session.clear_captioning();
}

/// Starts auto captions; returns "" or an error message.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_captionsStart(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    quality: JString,
    language: JString,
    source: JString,
) -> jstring {
    let (quality, language, source) =
        (string(&mut env, &quality), string(&mut env, &language), string(&mut env, &source));
    let result = session(handle).lock().unwrap().captions_start(&quality, &language, &source);
    to_java(&mut env, &result.err().unwrap_or_default())
}

/// `{"stage": …, "progress": f, "done": bool, "error": …}`, or "".
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_captionsStatus(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
) -> jstring {
    let status = session(handle).lock().unwrap().captions_status();
    let out = match status {
        None => String::new(),
        Some((stage, progress, done)) => json!({
            "stage": stage,
            "progress": progress,
            "done": done.is_some(),
            "error": done.and_then(|d| d.err()),
        })
        .to_string(),
    };
    to_java(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_opencut_android_Engine_modelDownloaded(
    mut env: JNIEnv,
    _: JClass,
    quality: JString,
) -> jboolean {
    let quality = match string(&mut env, &quality).as_str() {
        "fast" => editor::autocaption::Quality::Fast,
        "best" => editor::autocaption::Quality::Best,
        _ => editor::autocaption::Quality::Better,
    };
    quality.is_downloaded() as jboolean
}
