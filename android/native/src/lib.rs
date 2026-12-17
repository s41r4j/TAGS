//! JNI entry points for app.tags.hidden.Stego. Files come in as file descriptors from the
//! content resolver (borrowed: duplicated here, so Kotlin still owns and closes its own);
//! pictures' pixels as RGBA bytes. Results go back as JSON. A panic is caught and returned
//! as an error rather than taking the app down.

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use std::os::fd::{BorrowedFd, FromRawFd, IntoRawFd};
use tags_stego::{Extra, FileSource, Pixels};

fn file(fd: jint) -> Result<std::fs::File, String> {
    if fd < 0 {
        return Err("No file".into());
    }
    // SAFETY: Kotlin keeps `fd` open for the length of the call; we take our own copy.
    let owned = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned().map_err(|e| e.to_string())?;
    Ok(unsafe { std::fs::File::from_raw_fd(owned.into_raw_fd()) })
}

/// RGBA from Android (`Bitmap.copyPixelsToBuffer`, not premultiplied) as the crate's pixels:
/// RGB when the picture has no transparency, so a constant alpha isn't tested.
/// Pixels with their width, height and channels per pixel.
type Decoded = (Vec<u8>, usize, usize, usize);

fn pixels(env: &mut JNIEnv, rgba: &JByteArray, w: jint, h: jint, alpha: bool) -> Result<Option<Decoded>, String> {
    if rgba.is_null() || w <= 0 || h <= 0 {
        return Ok(None);
    }
    let b = env.convert_byte_array(rgba).map_err(|e| e.to_string())?;
    let (w, h) = (w as usize, h as usize);
    if b.len() != w * h * 4 {
        return Err("Pixel buffer has the wrong size".into());
    }
    if alpha {
        return Ok(Some((b, w, h, 4)));
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for p in b.as_chunks::<4>().0 {
        rgb.extend_from_slice(&p[..3]);
    }
    Ok(Some((rgb, w, h, 3)))
}

fn string(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(|x| x.into()).unwrap_or_default()
}

fn reply(env: &mut JNIEnv, r: Result<serde_json::Value, String>) -> jstring {
    let v = r.unwrap_or_else(|e| serde_json::json!({"error": e}));
    env.new_string(v.to_string()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("The check stopped unexpectedly".into()))
}

/// `inspect(fd, ext, rgba?, width, height, alpha)`: the report as JSON. With no pixels for a
/// lossless picture, the report's `wants` is "pixels": decode and call again.
#[no_mangle]
pub extern "system" fn Java_app_tags_hidden_Stego_inspect<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    fd: jint,
    ext: JString<'l>,
    rgba: JByteArray<'l>,
    w: jint,
    h: jint,
    alpha: bool,
) -> jstring {
    let ext = string(&mut env, &ext).to_lowercase();
    let px = pixels(&mut env, &rgba, w, h, alpha);
    let r = guarded(|| {
        let src = FileSource::new(file(fd)?).map_err(|e| e.to_string())?;
        let px = px?;
        let extra = Extra { pixels: px.as_ref().map(|(b, w, h, c)| Pixels { width: *w, height: *h, channels: *c, data: b }), ..Default::default() };
        let mut v = serde_json::to_value(tags_stego::inspect(&src, &ext, &extra)).map_err(|e| e.to_string())?;
        v["version"] = serde_json::json!(tags_stego::VERSION);
        Ok(v)
    });
    reply(&mut env, r)
}

/// `extract(fd, findingJson, rgba?, width, height, alpha, outFd)`: writes what the finding
/// points at to `outFd`; returns `{tag, ext, size}` or `{error}`.
#[no_mangle]
pub extern "system" fn Java_app_tags_hidden_Stego_extract<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    fd: jint,
    finding: JString<'l>,
    rgba: JByteArray<'l>,
    w: jint,
    h: jint,
    alpha: bool,
    out: jint,
) -> jstring {
    let finding = string(&mut env, &finding);
    let px = pixels(&mut env, &rgba, w, h, alpha);
    let r = guarded(|| {
        use std::io::Write;
        let f: serde_json::Value = serde_json::from_str(&finding).map_err(|e| e.to_string())?;
        let src = FileSource::new(file(fd)?).map_err(|e| e.to_string())?;
        let px = px?;
        let pxv = px.as_ref().map(|(b, w, h, c)| Pixels { width: *w, height: *h, channels: *c, data: b });
        let (tag, bytes, ext) = tags_stego::extract(&src, &f, pxv.as_ref())?;
        let mut o = file(out)?;
        o.write_all(&bytes).and_then(|_| o.flush()).map_err(|e| e.to_string())?;
        Ok(serde_json::json!({"tag": tag, "ext": ext, "size": bytes.len()}))
    });
    reply(&mut env, r)
}
