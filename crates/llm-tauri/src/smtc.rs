//! Windows System Media Transport Controls (SMTC) integration.
//!
//! Surfaces track metadata, artwork, and play/pause/next/previous buttons in
//! the Windows volume overlay and lock screen.

use std::sync::Arc;

use llm_api::ApiCommand;
use llm_core::{PlaybackSnapshot, PlaybackStatus};
use tauri::Manager;
use windows::core::HSTRING;
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

use crate::state::TauriAppState;

pub struct SmtcController {
    smtc: SystemMediaTransportControls,
    last_track_id: Option<String>,
    last_status: Option<u8>,
}

impl SmtcController {
    pub fn init(app: &tauri::AppHandle, state: Arc<TauriAppState>) -> Option<Self> {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let win = app.get_webview_window("main")?;
        let hwnd = match win.hwnd() {
            Ok(h) => h,
            Err(e) => {
                eprintln!("[llm] SMTC init failed: hwnd unavailable: {}", e);
                return None;
            }
        };
        let interop: ISystemMediaTransportControlsInterop = match windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >() {
            Ok(f) => f,
            Err(e) => {
                eprintln!("[llm] SMTC init failed: interop factory: {}", e);
                return None;
            }
        };
        let smtc: SystemMediaTransportControls = match unsafe { interop.GetForWindow(HWND(hwnd.0)) }
        {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[llm] SMTC init failed: GetForWindow: {}", e);
                return None;
            }
        };

        let _ = smtc.SetIsEnabled(true);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);
        let _ = smtc.SetIsStopEnabled(true);

        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_sender, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let Ok(button) = args.Button() else {
                return Ok(());
            };
            match button {
                SystemMediaTransportControlsButton::Play => {
                    state.handle_api_command(ApiCommand::Play);
                }
                SystemMediaTransportControlsButton::Pause => {
                    state.handle_api_command(ApiCommand::Pause);
                }
                SystemMediaTransportControlsButton::Next => {
                    state.handle_api_command(ApiCommand::Next);
                }
                SystemMediaTransportControlsButton::Previous => {
                    if state.engine.snapshot().position_secs > 3.0 {
                        state.seek_to(0.0);
                    } else {
                        state.handle_api_command(ApiCommand::Previous);
                    }
                }
                SystemMediaTransportControlsButton::Stop => {
                    state.handle_api_command(ApiCommand::Pause);
                }
                _ => {}
            }
            Ok(())
        });
        let _ = smtc.ButtonPressed(&handler);

        Some(Self {
            smtc,
            last_track_id: None,
            last_status: None,
        })
    }

    pub fn sync(&mut self, snap: &PlaybackSnapshot) {
        let status_code = match snap.status {
            PlaybackStatus::Playing => 1,
            PlaybackStatus::Paused => 2,
            PlaybackStatus::Loading => 3,
            PlaybackStatus::Idle | PlaybackStatus::Ended | PlaybackStatus::Error(_) => 0,
        };
        if self.last_status != Some(status_code) {
            self.last_status = Some(status_code);
            let win_status = match status_code {
                1 => MediaPlaybackStatus::Playing,
                2 => MediaPlaybackStatus::Paused,
                3 => MediaPlaybackStatus::Changing,
                _ => MediaPlaybackStatus::Stopped,
            };
            let _ = self.smtc.SetPlaybackStatus(win_status);
        }

        let track_id = snap.current_track.as_ref().map(|t| t.id.clone());
        if self.last_track_id != track_id {
            self.last_track_id = track_id;
            let Ok(updater) = self.smtc.DisplayUpdater() else {
                return;
            };
            let _ = updater.ClearAll();
            if let Some(ref track) = snap.current_track {
                let _ = updater.SetType(MediaPlaybackType::Music);
                if let Ok(props) = updater.MusicProperties() {
                    let _ = props.SetTitle(&HSTRING::from(&track.title));
                    let _ = props.SetArtist(&HSTRING::from(track.artists.join(", ")));
                    if let Some(ref album) = track.album {
                        let _ = props.SetAlbumTitle(&HSTRING::from(album));
                    }
                }
                if let Some(ref url) = track.thumbnail_url {
                    if url.starts_with("https://") || url.starts_with("http://") {
                        if let Ok(uri) = Uri::CreateUri(&HSTRING::from(url)) {
                            if let Ok(stream_ref) = RandomAccessStreamReference::CreateFromUri(&uri)
                            {
                                let _ = updater.SetThumbnail(&stream_ref);
                            }
                        }
                    }
                }
            }
            let _ = updater.Update();
        }
    }
}
