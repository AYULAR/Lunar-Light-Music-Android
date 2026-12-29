//! `Lunar.open` and `Lunar.call` as Kotlin sees them.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use jni::objects::{JClass, JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::{json, Value};

use crate::Lunar;

static LUNAR: OnceLock<Arc<Lunar>> = OnceLock::new();

fn read(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

/// Lets the connection to the computer ask Android for the network's name servers. Once, before `open`.
#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_Lunar_context(env: JNIEnv, _class: JClass, app: JObject) {
    let (Ok(vm), Ok(app)) = (env.get_java_vm(), env.new_global_ref(app)) else { return };
    // Both stay for as long as the app runs.
    unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), app.as_raw().cast()) };
    std::mem::forget(app);
}

/// Returns what went wrong, or an empty string.
#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_Lunar_open(
    mut env: JNIEnv,
    _class: JClass,
    files: JString,
    cache: JString,
) -> jstring {
    let (files, cache) = (read(&mut env, &files), read(&mut env, &cache));
    let err = if LUNAR.get().is_some() {
        String::new()
    } else {
        match catch_unwind(|| Lunar::open(Path::new(&files), Path::new(&cache))) {
            Ok(Ok(l)) => {
                let _ = LUNAR.set(l);
                String::new()
            }
            Ok(Err(e)) => e,
            Err(_) => "開始できませんでした".to_string(),
        }
    };
    env.new_string(err).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_Lunar_call(
    mut env: JNIEnv,
    _class: JClass,
    cmd: JString,
    args: JString,
) -> jstring {
    let (cmd, args) = (read(&mut env, &cmd), read(&mut env, &args));
    let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
    let out = match LUNAR.get() {
        None => json!({ "ok": false, "error": "まだ準備ができていません" }),
        // A mistake in here must not take the app down with it.
        Some(l) => catch_unwind(AssertUnwindSafe(|| l.call(&cmd, &args)))
            .unwrap_or_else(|_| json!({ "ok": false, "error": "内部エラー" })),
    };
    env.new_string(out.to_string()).map_or(std::ptr::null_mut(), |s| s.into_raw())
}
