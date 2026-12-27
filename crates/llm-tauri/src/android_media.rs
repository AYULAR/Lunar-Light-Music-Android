//! Android MediaSession / ForegroundService / AudioFocus JNI bridge.
//!
//! Mirrors desktop MPRIS / SMTC controllers by syncing track metadata and
//! playback state to `MediaBridge.kt`, and handling media actions dispatched
//! from notification buttons, lock screen controls, and Bluetooth headsets.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use llm_api::ApiCommand;
use llm_core::{PlaybackSnapshot, PlaybackStatus};
use llm_storage::AuthProvider;
use llm_ytm::cookies::CookieJar;
use tauri::{AppHandle, Emitter};

use crate::state::TauriAppState;

static ANDROID_STATE: OnceLock<Arc<TauriAppState>> = OnceLock::new();
static ANDROID_APP: OnceLock<AppHandle> = OnceLock::new();
static ANDROID_BRIDGE: OnceLock<JniHandles> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_MediaBridge_nativeLoginCookies(
    mut env: JNIEnv,
    _class: JClass,
    cookie_header: JString,
) {
    let Ok(header_jstr) = env.get_string(&cookie_header) else {
        let _ = env.exception_clear();
        return;
    };
    let header: String = header_jstr.into();
    let Some(state) = ANDROID_STATE.get().cloned() else {
        return;
    };
    let app = ANDROID_APP.get().cloned();
    std::thread::spawn(move || {
        let jar = CookieJar::parse_header(&header);
        match crate::commands::apply_auth_jar(
            &state,
            jar,
            AuthProvider::WebViewLogin,
            Some("AndroidWebView".to_string()),
        ) {
            Ok(_) => {
                if let Some(handle) = app {
                    let _ = handle.emit_to("main", "auth-ready", true);
                }
            }
            Err(e) => {
                eprintln!("[auth] Android WebView login apply failed: {}", e);
            }
        }
    });
}

pub fn open_android_login_window() -> Result<(), String> {
    let handles = bridge().ok_or("JNI を利用できません")?;
    let mut env = handles
        .vm
        .attach_current_thread()
        .map_err(|e| format!("JNI attach 失敗: {}", e))?;
    let cls: &JClass = handles.bridge_class.as_obj().into();
    env.call_static_method(
        cls,
        "openLoginActivity",
        "(Landroid/content/Context;)V",
        &[JValue::Object(handles.context.as_obj())],
    )
    .map_err(|e| {
        let _ = env.exception_clear();
        format!("ログイン画面起動失敗: {}", e)
    })?;
    Ok(())
}

pub fn share_android_link(url: &str, title: &str) -> Result<(), String> {
    let handles = bridge().ok_or("JNI を利用できません")?;
    let mut env = handles
        .vm
        .attach_current_thread()
        .map_err(|e| format!("JNI attach 失敗: {}", e))?;
    let result = (|| {
        let url = JObject::from(env.new_string(url)?);
        let title = JObject::from(env.new_string(title)?);
        let cls: &JClass = handles.bridge_class.as_obj().into();
        env.call_static_method(
            cls,
            "shareLink",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(handles.context.as_obj()),
                JValue::Object(&url),
                JValue::Object(&title),
            ],
        )?;
        Ok::<(), jni::errors::Error>(())
    })();
    result.map_err(|e| {
        let _ = env.exception_clear();
        format!("共有画面の起動失敗: {}", e)
    })
}

pub fn set_android_system_bar_theme(is_light: bool, follow_system: bool) {
    let Some(handles) = bridge() else {
        return;
    };
    if let Ok(mut env) = handles.vm.attach_current_thread() {
        let cls: &JClass = handles.bridge_class.as_obj().into();
        let res = env.call_static_method(
            cls,
            "setSystemBarAppearance",
            "(ZZ)V",
            &[
                JValue::Bool(is_light.into()),
                JValue::Bool(follow_system.into()),
            ],
        );
        if res.is_err() {
            let _ = env.exception_clear();
        }
    }
}

pub fn set_android_high_refresh_rate(on: bool) {
    let Some(handles) = bridge() else {
        return;
    };
    if let Ok(mut env) = handles.vm.attach_current_thread() {
        let cls: &JClass = handles.bridge_class.as_obj().into();
        let res = env.call_static_method(
            cls,
            "setHighRefreshRate",
            "(Z)V",
            &[JValue::Bool(if on { 1 } else { 0 })],
        );
        if res.is_err() {
            let _ = env.exception_clear();
        }
    }
}

/// Whether Android is on mobile data, or `None` while offline. An unknown
/// network counts as not mobile.
pub fn is_on_mobile_data() -> Option<bool> {
    let Some(handles) = bridge() else {
        return Some(false);
    };
    let Ok(mut env) = handles.vm.attach_current_thread() else {
        return Some(false);
    };
    let cls: &JClass = handles.bridge_class.as_obj().into();
    let kind = env
        .call_static_method(
            cls,
            "networkKind",
            "(Landroid/content/Context;)I",
            &[JValue::Object(handles.context.as_obj())],
        )
        .and_then(|v| v.i());
    match kind {
        Ok(0) => None,
        Ok(k) => Some(k == 1),
        Err(_) => {
            let _ = env.exception_clear();
            Some(false)
        }
    }
}

/// Signs the login screen out, which keeps its own cookies.
pub fn clear_android_login_cookies() {
    let Some(handles) = bridge() else {
        return;
    };
    if let Ok(mut env) = handles.vm.attach_current_thread() {
        let cls: &JClass = handles.bridge_class.as_obj().into();
        if env
            .call_static_method(cls, "clearLoginCookies", "()V", &[])
            .is_err()
        {
            let _ = env.exception_clear();
        }
    }
}

pub fn read_android_login_cookies() -> Result<String, String> {
    let handles = bridge().ok_or("JNI を利用できません")?;
    let mut env = handles
        .vm
        .attach_current_thread()
        .map_err(|e| format!("JNI attach 失敗: {}", e))?;
    let cls: &JClass = handles.bridge_class.as_obj().into();
    let obj = env
        .call_static_method(cls, "readLoginCookies", "()Ljava/lang/String;", &[])
        .map_err(|e| {
            let _ = env.exception_clear();
            format!("Cookie 読み取り失敗: {}", e)
        })?
        .l()
        .map_err(|e| {
            let _ = env.exception_clear();
            format!("Cookie 変換失敗: {}", e)
        })?;
    let jstr = JString::from(obj);
    let rust_str: String = env
        .get_string(&jstr)
        .map_err(|e| {
            let _ = env.exception_clear();
            format!("Cookie 文字列化失敗: {}", e)
        })?
        .into();
    Ok(rust_str)
}

#[no_mangle]
pub extern "system" fn Java_com_ayular_lunar_1light_1music_MediaBridge_nativeMediaAction(
    mut env: JNIEnv,
    _class: JClass,
    action: JString,
) {
    let Ok(action_jstr) = env.get_string(&action) else {
        let _ = env.exception_clear();
        return;
    };
    let action_str: String = action_jstr.into();
    let Some(state) = ANDROID_STATE.get() else {
        return;
    };

    if let Some(ms_str) = action_str.strip_prefix("seek:") {
        if let Ok(ms) = ms_str.parse::<u64>() {
            state.seek_to(ms as f64 / 1000.0);
            state.wake_loop();
        }
        return;
    }

    match action_str.as_str() {
        "play" => state.handle_api_command(ApiCommand::Play),
        "pause" | "stop" => state.handle_api_command(ApiCommand::Pause),
        "next" => state.handle_api_command(ApiCommand::Next),
        "prev" => {
            if state.engine.snapshot().position_secs > 3.0 {
                state.seek_to(0.0);
            } else {
                state.handle_api_command(ApiCommand::Previous);
            }
        }
        _ => {}
    }
    state.wake_loop();
}

struct JniHandles {
    vm: JavaVM,
    context: GlobalRef,
    bridge_class: GlobalRef,
}

impl JniHandles {
    fn load() -> Option<Self> {
        let ctx = ndk_context::android_context();
        let vm_ptr = ctx.vm().cast::<jni::sys::JavaVM>();
        let obj_ptr: jni::sys::jobject = ctx.context().cast();
        if vm_ptr.is_null() || obj_ptr.is_null() {
            return None;
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context_local = unsafe { JObject::from_raw(obj_ptr) };
        let context = env.new_global_ref(&context_local).ok()?;
        // Avoid deleting the borrowed ndk_context local reference.
        std::mem::forget(context_local);

        let class_loader = env
            .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .ok()?
            .l()
            .ok()?;
        let class_name = env
            .new_string("com.ayular.lunar_light_music.MediaBridge")
            .ok()?;
        let bridge_obj = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .ok()?
            .l()
            .ok()?;
        let bridge_class = env.new_global_ref(&bridge_obj).ok()?;
        let _ = env.exception_clear();
        drop(env);

        Some(Self {
            vm,
            context,
            bridge_class,
        })
    }
}

/// The process-wide JNI handles, created on first use and retried until available.
fn bridge() -> Option<&'static JniHandles> {
    if ANDROID_BRIDGE.get().is_none() {
        let _ = ANDROID_BRIDGE.set(JniHandles::load()?);
    }
    ANDROID_BRIDGE.get()
}

pub struct AndroidMediaController {
    last_track_id: Option<String>,
    last_status: Option<i32>,
    last_position_secs: f64,
    last_sync: Instant,
}

impl AndroidMediaController {
    pub fn init(app: AppHandle, state: Arc<TauriAppState>) -> Self {
        let _ = ANDROID_APP.set(app);
        let _ = ANDROID_STATE.set(state);
        Self {
            last_track_id: None,
            last_status: None,
            last_position_secs: 0.0,
            last_sync: Instant::now() - Duration::from_secs(10),
        }
    }

    pub fn sync(&mut self, snap: &PlaybackSnapshot) {
        let status_code: i32 = match snap.status {
            PlaybackStatus::Playing if snap.waiting_for_network => 3,
            PlaybackStatus::Playing => 1,
            PlaybackStatus::Paused => 2,
            PlaybackStatus::Loading => 3,
            PlaybackStatus::Idle | PlaybackStatus::Ended | PlaybackStatus::Error(_) => 0,
        };
        let track_id = snap.current_track.as_ref().map(|t| t.id.clone());

        let changed = track_id != self.last_track_id || Some(status_code) != self.last_status;
        // The system counts the position on by itself; `seeked` catches where it is off.
        let periodic_refresh =
            status_code == 1 && self.last_sync.elapsed() >= Duration::from_secs(30);
        // A seek must reach the lock screen at once, also while paused.
        let expected_secs = self.last_position_secs
            + if status_code == 1 {
                self.last_sync.elapsed().as_secs_f64()
            } else {
                0.0
            };
        let seeked = (snap.position_secs - expected_secs).abs() > 2.0;
        if !changed && !periodic_refresh && !seeked {
            return;
        }
        let Some(handles) = bridge() else {
            return;
        };

        let (title, artist, album, thumb) = match snap.current_track.as_ref() {
            Some(t) => (
                t.title.as_str(),
                t.artists.join(", "),
                t.album.as_deref().unwrap_or(""),
                t.thumbnail_url.as_deref().unwrap_or(""),
            ),
            None => ("", String::new(), "", ""),
        };
        let position_ms = (snap.position_secs.max(0.0) * 1000.0) as i64;
        let duration_ms = (snap.duration_secs.max(0.0) * 1000.0) as i64;

        if let Ok(mut env) = handles.vm.attach_current_thread() {
            let result = (|| -> jni::errors::Result<()> {
                let j_title = env.new_string(title)?;
                let j_artist = env.new_string(artist)?;
                let j_album = env.new_string(album)?;
                let j_thumb = env.new_string(thumb)?;
                let cls: &JClass = handles.bridge_class.as_obj().into();
                env.call_static_method(
                    cls,
                    "syncPlayback",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IJJ)V",
                    &[
                        JValue::Object(handles.context.as_obj()),
                        JValue::Object(&j_title),
                        JValue::Object(&j_artist),
                        JValue::Object(&j_album),
                        JValue::Object(&j_thumb),
                        JValue::Int(status_code),
                        JValue::Long(position_ms),
                        JValue::Long(duration_ms),
                    ],
                )?;
                Ok(())
            })();
            if result.is_err() {
                let _ = env.exception_clear();
            }
        }

        self.last_track_id = track_id;
        self.last_status = Some(status_code);
        self.last_position_secs = snap.position_secs;
        self.last_sync = Instant::now();
    }
}
