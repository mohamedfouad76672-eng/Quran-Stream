//! Lightweight GitHub Releases update checker (zero extra dependencies).
//!
//! Queries `https://api.github.com/repos/<owner>/<repo>/releases/latest` on
//! demand from Settings › About and compares semantic versions against
//! [`crate::app::APP_VERSION`].

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde::Deserialize;

use crate::app::APP_VERSION;

pub const DEFAULT_UPDATE_REPO: &str = "mohamedfouad76672-eng/Quran-Stream";
const USER_AGENT: &str = concat!("quran-stream/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub notes: String,
}

#[derive(Clone, Debug)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available(UpdateInfo),
    Failed(String),
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
}

pub struct Updater {
    pub status: UpdateStatus,
    tx: Sender<UpdateStatus>,
    rx: Receiver<UpdateStatus>,
}

impl Updater {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            status: UpdateStatus::Idle,
            tx,
            rx,
        }
    }

    pub fn is_checking(&self) -> bool {
        matches!(self.status, UpdateStatus::Checking)
    }

    /// Start an async check against GitHub Releases for `repo` (`owner/name`).
    pub fn check_now(
        &mut self,
        handle: &tokio::runtime::Handle,
        repo: &str,
        ctx: &eframe::egui::Context,
    ) {
        if self.is_checking() {
            return;
        }
        let repo = repo.trim().trim_matches('/').to_owned();
        let repo = if repo.is_empty() || !repo.contains('/') {
            DEFAULT_UPDATE_REPO.to_owned()
        } else {
            repo
        };
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        self.status = UpdateStatus::Checking;
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        handle.spawn(async move {
            let result = fetch_latest_release(&url).await;
            let status = match result {
                Ok(rel) => {
                    let remote = rel
                        .tag_name
                        .trim_start_matches(['v', 'V'])
                        .trim()
                        .to_owned();
                    if is_newer_version(&remote, APP_VERSION) {
                        let notes = rel
                            .body
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .take(4)
                            .collect::<Vec<_>>()
                            .join("\n");
                        UpdateStatus::Available(UpdateInfo {
                            version: remote,
                            release_url: rel.html_url,
                            notes,
                        })
                    } else {
                        UpdateStatus::UpToDate(APP_VERSION.to_owned())
                    }
                }
                Err(err) => UpdateStatus::Failed(err),
            };
            let _ = tx.send(status);
            ctx.request_repaint();
        });
    }

    pub fn tick(&mut self) {
        while let Ok(status) = self.rx.try_recv() {
            self.status = status;
        }
    }
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

async fn fetch_latest_release(url: &str) -> Result<GithubRelease, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("http client error: {e}"))?;
    let resp = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("network error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json::<GithubRelease>()
        .await
        .map_err(|e| format!("parse error: {e}"))
}

/// Parse `"v2.13.0"` or `"2.13.0-beta.1"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `remote` is strictly newer than `current`.
pub fn is_newer_version(remote: &str, current: &str) -> bool {
    match (parse_semver(remote), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

/// Open an external HTTP(S) or mailto: URL using the OS default handler.
pub fn open_in_browser(url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") && !url.starts_with("mailto:") {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer_version("v2.13.0", "2.12.2"));
        assert!(is_newer_version("3.0.0", "2.99.9"));
        assert!(!is_newer_version("v2.12.2", "2.12.2"));
        assert!(!is_newer_version("2.12.1", "2.12.2"));
        assert_eq!(parse_semver("v1.4.2-rc1"), Some((1, 4, 2)));
        assert_eq!(parse_semver("invalid"), None);
    }
}
