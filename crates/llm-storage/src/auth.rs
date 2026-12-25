use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use llm_core::AppSettings;
use serde::{Deserialize, Serialize};

use crate::cache::atomic_write_private;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYRING_SERVICE: &str = "lunar-light-music";
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYRING_USER: &str = "ytm-cookies";
const KEYRING_SECRETS_USER: &str = "app-secrets";

/// Secret settings kept out of `settings.json` (API token, Last.fm credentials).
/// Stored via `AuthStore` in the OS keyring when available, else a `0600` file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSecrets {
    pub api_token: String,
    pub lastfm_api_key: String,
    pub lastfm_api_secret: String,
    pub lastfm_session_key: String,
}

impl AppSecrets {
    pub fn from_settings(s: &AppSettings) -> Self {
        Self {
            api_token: s.api_token.clone(),
            lastfm_api_key: s.lastfm_api_key.clone(),
            lastfm_api_secret: s.lastfm_api_secret.clone(),
            lastfm_session_key: s.lastfm_session_key.clone(),
        }
    }

    pub fn apply_to(&self, s: &mut AppSettings) {
        s.api_token = self.api_token.clone();
        s.lastfm_api_key = self.lastfm_api_key.clone();
        s.lastfm_api_secret = self.lastfm_api_secret.clone();
        s.lastfm_session_key = self.lastfm_session_key.clone();
    }

    pub fn has_any(&self) -> bool {
        !self.api_token.is_empty()
            || !self.lastfm_api_key.is_empty()
            || !self.lastfm_api_secret.is_empty()
            || !self.lastfm_session_key.is_empty()
    }

    /// Fills empty fields from `other` (used for legacy settings.json migration).
    pub fn fill_missing_from(&mut self, other: &AppSecrets) -> bool {
        let mut changed = false;
        for (dst, src) in [
            (&mut self.api_token, &other.api_token),
            (&mut self.lastfm_api_key, &other.lastfm_api_key),
            (&mut self.lastfm_api_secret, &other.lastfm_api_secret),
            (&mut self.lastfm_session_key, &other.lastfm_session_key),
        ] {
            if dst.is_empty() && !src.is_empty() {
                *dst = src.clone();
                changed = true;
            }
        }
        changed
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AuthProvider {
    BrowserImport,
    CookiesFile,
    HeaderPaste,
    WebViewLogin,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AuthStorageBackend {
    Keyring,
    PrivateFile,
}

/// Non-secret metadata persisted in `~/.config/lunar-light-music/auth-meta.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AuthMeta {
    pub provider: AuthProvider,
    pub browser: Option<String>,
    pub account_name: Option<String>,
    pub updated_at_epoch: u64,
    pub backend: AuthStorageBackend,
}

/// Unified credential store for YouTube Music cookies.
/// Prefers OS keyring (`Secret Service`) and falls back to `0600` private file storage.
/// Never stores auth cookies in `settings.json` and never logs cookie values.
#[derive(Debug, Clone)]
pub struct AuthStore {
    config_dir: PathBuf,
    #[cfg_attr(target_os = "android", allow(dead_code))]
    use_keyring: bool,
}

impl AuthStore {
    pub fn new_default() -> Result<Self, String> {
        let base = dirs::config_dir()
            .ok_or_else(|| "Could not determine system config directory".to_string())?;
        Ok(Self::with_dir(base.join("lunar-light-music")))
    }

    pub fn with_dir(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            use_keyring: cfg!(not(any(target_os = "android", target_os = "ios"))),
        }
    }

    /// Creates a store that skips OS keyring (useful for isolated unit tests).
    pub fn with_dir_file_only(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            use_keyring: false,
        }
    }

    pub fn meta_path(&self) -> PathBuf {
        self.config_dir.join("auth-meta.json")
    }

    pub fn private_cookie_path(&self) -> PathBuf {
        self.config_dir.join("auth-cookies.txt")
    }

    pub fn secrets_path(&self) -> PathBuf {
        self.config_dir.join("auth-secrets.json")
    }

    pub fn legacy_cookie_path(&self) -> PathBuf {
        self.config_dir.join("cookies.txt")
    }

    pub fn ytdlp_runtime_cookie_path(&self) -> PathBuf {
        self.config_dir.join(".ytdlp-cookies.txt")
    }

    fn set_private_perms(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }

    fn write_private_file(&self, path: &Path, content: &str) -> Result<(), String> {
        fs::create_dir_all(&self.config_dir)
            .map_err(|e| format!("Failed to create config dir {:?}: {}", self.config_dir, e))?;
        atomic_write_private(path, content.as_bytes())?;
        Self::set_private_perms(path);
        Ok(())
    }

    /// Stores `content` in the keyring entry `user` when available, else in the
    /// `0600` fallback file (removed when the keyring copy succeeds).
    fn save_secret_blob(
        &self,
        _user: &str,
        path: &Path,
        content: &str,
    ) -> Result<AuthStorageBackend, String> {
        fs::create_dir_all(&self.config_dir)
            .map_err(|e| format!("Failed to create config dir {:?}: {}", self.config_dir, e))?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, _user) {
                if entry.set_password(content).is_ok()
                    && entry.get_password().ok().as_deref() == Some(content)
                {
                    // Remove plain fallback file only after verifying keyring read-back
                    let _ = fs::remove_file(path);
                    return Ok(AuthStorageBackend::Keyring);
                }
                // Falling back to PrivateFile (e.g. blob exceeds OS keyring size limit):
                // clear any stale keyring entry so it cannot shadow the newer file on load.
                let _ = entry.delete_credential();
            }
        }
        self.write_private_file(path, content)?;
        Ok(AuthStorageBackend::PrivateFile)
    }

    fn load_secret_blob(&self, _user: &str, path: &Path) -> Option<String> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, _user) {
                if let Ok(secret) = entry.get_password() {
                    if !secret.trim().is_empty() {
                        return Some(secret);
                    }
                }
            }
        }
        fs::read_to_string(path)
            .ok()
            .filter(|s| !s.trim().is_empty())
    }

    pub fn load_secrets(&self) -> AppSecrets {
        let Some(raw) = self.load_secret_blob(KEYRING_SECRETS_USER, &self.secrets_path()) else {
            return AppSecrets::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_secrets(&self, secrets: &AppSecrets) -> Result<AuthStorageBackend, String> {
        let content = serde_json::to_string(secrets)
            .map_err(|e| format!("Failed to serialize app secrets: {}", e))?;
        self.save_secret_blob(KEYRING_SECRETS_USER, &self.secrets_path(), &content)
    }

    pub fn save_netscape_cookies(
        &self,
        netscape_content: &str,
        provider: AuthProvider,
        browser: Option<String>,
        account_name: Option<String>,
    ) -> Result<AuthStorageBackend, String> {
        let backend =
            self.save_secret_blob("ytm-cookies", &self.private_cookie_path(), netscape_content)?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let meta = AuthMeta {
            provider,
            browser,
            account_name,
            updated_at_epoch: now,
            backend,
        };
        let meta_json = serde_json::to_vec_pretty(&meta)
            .map_err(|e| format!("Failed to serialize auth metadata: {}", e))?;
        atomic_write_private(&self.meta_path(), &meta_json)?;
        Self::set_private_perms(&self.meta_path());

        // Keep runtime yt-dlp cookie file in sync if it already exists
        if self.ytdlp_runtime_cookie_path().exists() {
            let _ = self.write_private_file(&self.ytdlp_runtime_cookie_path(), netscape_content);
        }

        Ok(backend)
    }

    pub fn load_netscape_cookies(&self) -> Option<String> {
        if let Some(content) = self.load_secret_blob("ytm-cookies", &self.private_cookie_path()) {
            return Some(content);
        }

        // Migrate legacy `cookies.txt` if present
        let legacy_path = self.legacy_cookie_path();
        if let Ok(legacy) = fs::read_to_string(&legacy_path) {
            if !legacy.trim().is_empty() {
                if self
                    .save_netscape_cookies(&legacy, AuthProvider::CookiesFile, None, None)
                    .is_ok()
                {
                    let _ = fs::remove_file(&legacy_path);
                }
                return Some(legacy);
            }
        }

        // Recover from `.ytdlp-cookies.txt` (on Windows <= v0.1.16, missing
        // `windows-native` keyring caused `auth-cookies.txt` to be deleted
        // while the runtime cookie file stayed on disk).
        let runtime_path = self.ytdlp_runtime_cookie_path();
        if let Ok(runtime) = fs::read_to_string(&runtime_path) {
            if !runtime.trim().is_empty() {
                let meta = self.load_meta();
                let (provider, browser, account_name) = match meta {
                    Some(m) => (m.provider, m.browser, m.account_name),
                    None => (AuthProvider::CookiesFile, None, None),
                };
                let _ = self.save_netscape_cookies(&runtime, provider, browser, account_name);
                return Some(runtime);
            }
        }

        None
    }

    /// Materializes a `0600` runtime cookie file for `yt-dlp` when auth cookies exist.
    pub fn materialize_temp_cookie_file(&self) -> Result<Option<PathBuf>, String> {
        let Some(content) = self.load_netscape_cookies() else {
            return Ok(None);
        };
        let path = self.ytdlp_runtime_cookie_path();
        self.write_private_file(&path, &content)?;
        Ok(Some(path))
    }

    pub fn load_meta(&self) -> Option<AuthMeta> {
        let raw = fs::read_to_string(self.meta_path()).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn clear(&self) -> Result<(), String> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
                let _ = entry.delete_credential();
            }
        }
        for path in [
            self.private_cookie_path(),
            self.legacy_cookie_path(),
            self.ytdlp_runtime_cookie_path(),
            self.meta_path(),
        ] {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_store_file_fallback_roundtrip_and_clear() {
        let dir = std::env::temp_dir().join(format!("llm-auth-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = AuthStore::with_dir_file_only(dir.clone());

        let sample = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSAPISID\tdummy\n";
        let backend = store
            .save_netscape_cookies(
                sample,
                AuthProvider::CookiesFile,
                None,
                Some("Test User".to_string()),
            )
            .unwrap();
        assert_eq!(backend, AuthStorageBackend::PrivateFile);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(store.private_cookie_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        assert_eq!(store.load_netscape_cookies().as_deref(), Some(sample));
        let meta = store.load_meta().unwrap();
        assert_eq!(meta.provider, AuthProvider::CookiesFile);
        assert_eq!(meta.account_name.as_deref(), Some("Test User"));

        let runtime = store.materialize_temp_cookie_file().unwrap().unwrap();
        assert!(runtime.exists());

        store.clear().unwrap();
        assert!(store.load_netscape_cookies().is_none());
        assert!(store.load_meta().is_none());
        assert!(!runtime.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auth_store_secrets_file_fallback_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("llm-auth-secrets-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = AuthStore::with_dir_file_only(dir.clone());

        assert!(!store.load_secrets().has_any());

        let secrets = AppSecrets {
            api_token: "tok-secret".to_string(),
            lastfm_api_key: "lf-key".to_string(),
            lastfm_api_secret: "lf-secret".to_string(),
            lastfm_session_key: "lf-session".to_string(),
        };
        let backend = store.save_secrets(&secrets).unwrap();
        assert_eq!(backend, AuthStorageBackend::PrivateFile);
        assert_eq!(store.load_secrets(), secrets);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(store.secrets_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Clearing cookies must not wipe app secrets.
        store.clear().unwrap();
        assert_eq!(store.load_secrets(), secrets);

        let _ = fs::remove_file(store.secrets_path());
        assert!(!store.load_secrets().has_any());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auth_store_recovers_from_runtime_cookie_file() {
        let dir =
            std::env::temp_dir().join(format!("llm-auth-recover-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = AuthStore::with_dir_file_only(dir.clone());

        let sample = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSAPISID\tdummy\n";
        fs::write(store.ytdlp_runtime_cookie_path(), sample).unwrap();

        let meta = AuthMeta {
            provider: AuthProvider::WebViewLogin,
            browser: Some("WebViewLogin".to_string()),
            account_name: Some("Recovered User".to_string()),
            updated_at_epoch: 12345,
            backend: AuthStorageBackend::Keyring,
        };
        fs::write(store.meta_path(), serde_json::to_vec_pretty(&meta).unwrap()).unwrap();

        assert!(!store.private_cookie_path().exists());
        let loaded = store.load_netscape_cookies();
        assert_eq!(loaded.as_deref(), Some(sample));
        assert!(store.private_cookie_path().exists());

        let migrated_meta = store.load_meta().unwrap();
        assert_eq!(migrated_meta.provider, AuthProvider::WebViewLogin);
        assert_eq!(migrated_meta.browser.as_deref(), Some("WebViewLogin"));
        assert_eq!(
            migrated_meta.account_name.as_deref(),
            Some("Recovered User")
        );
        assert_eq!(migrated_meta.backend, AuthStorageBackend::PrivateFile);

        let _ = fs::remove_dir_all(&dir);
    }
}
