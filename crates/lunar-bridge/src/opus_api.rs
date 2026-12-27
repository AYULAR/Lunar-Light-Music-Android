//! The Opus decoder as the player calls it: whole packets in, 16-bit sound out.

use jni::objects::{JByteBuffer, JClass};
use jni::sys::{jint, jlong};
use jni::JNIEnv;
use opus::{Channels, Decoder};

/// 120 ms at 48 kHz, the longest packet there is.
const MOST: usize = 5760;

struct Held {
    decoder: Decoder,
    channels: usize,
    pcm: Vec<i16>,
}

#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_Opus_open(
    _env: JNIEnv,
    _class: JClass,
    channels: jint,
) -> jlong {
    let kind = if channels == 1 { Channels::Mono } else { Channels::Stereo };
    match Decoder::new(48000, kind) {
        Ok(decoder) => {
            let channels = kind as usize;
            Box::into_raw(Box::new(Held { decoder, channels, pcm: vec![0; MOST * channels] })) as jlong
        }
        Err(_) => 0,
    }
}

/// The number of bytes written at `at`, or -1 for a packet that makes no sense.
///
/// # Safety
/// `held` comes from `open` and has not been closed; both buffers are direct.
#[no_mangle]
pub unsafe extern "system" fn Java_com_ayular_lunar_1light_1music_Opus_decode(
    env: JNIEnv,
    _class: JClass,
    held: jlong,
    packet: JByteBuffer,
    size: jint,
    out: JByteBuffer,
    at: jint,
) -> jint {
    let held = &mut *(held as *mut Held);
    let (Ok(src), Ok(src_size), Ok(dst), Ok(dst_size)) = (
        env.get_direct_buffer_address(&packet),
        env.get_direct_buffer_capacity(&packet),
        env.get_direct_buffer_address(&out),
        env.get_direct_buffer_capacity(&out),
    ) else {
        return -1;
    };
    let (Ok(size), Ok(at)) = (usize::try_from(size), usize::try_from(at)) else {
        return -1;
    };
    // An empty packet would ask libopus to make something up.
    if size == 0 || size > src_size {
        return -1;
    }
    let packet = std::slice::from_raw_parts(src, size);
    let Ok(frames) = held.decoder.decode(packet, &mut held.pcm, false) else {
        return -1;
    };
    let bytes = frames * held.channels * 2;
    if at + bytes > dst_size {
        return -1;
    }
    std::ptr::copy_nonoverlapping(held.pcm.as_ptr().cast::<u8>(), dst.add(at), bytes);
    bytes as jint
}

/// # Safety
/// `held` comes from `open` and has not been closed.
#[no_mangle]
pub unsafe extern "system" fn Java_com_ayular_lunar_1light_1music_Opus_reset(
    _env: JNIEnv,
    _class: JClass,
    held: jlong,
) {
    let _ = (*(held as *mut Held)).decoder.reset_state();
}

/// # Safety
/// `held` comes from `open` and is not used again.
#[no_mangle]
pub unsafe extern "system" fn Java_com_ayular_lunar_1light_1music_Opus_close(
    _env: JNIEnv,
    _class: JClass,
    held: jlong,
) {
    drop(Box::from_raw(held as *mut Held));
}
