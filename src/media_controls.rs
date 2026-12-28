//! Windows Taskbar title integration & SMTC-ready media controls bridge.
//!
//! Keeps the Windows Taskbar button, Alt+Tab switcher, and Volume Mixer entry
//! updated with the currently playing surah and reciter without adding heavy
//! external WinRT dependencies. The [`MediaEvent`] queue is ready for hardware
//! media keys / WinRT SMTC backends to push events into [`App`].

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Stop,
}

pub struct MediaControls {
    last_title: String,
    last_status: MediaPlaybackStatus,
    event_rx: Receiver<MediaEvent>,
    #[allow(dead_code)]
    event_tx: Sender<MediaEvent>,
}

impl MediaControls {
    pub fn new() -> Self {
        let (event_tx, event_rx) = mpsc::channel();
        Self {
            last_title: String::new(),
            last_status: MediaPlaybackStatus::Stopped,
            event_rx,
            event_tx,
        }
    }

    /// Update the OS taskbar / window title when track or playback status changes.
    /// No-ops if nothing changed since the previous call to avoid spamming IPC.
    pub fn sync_now_playing(
        &mut self,
        ctx: &egui::Context,
        app_name: &str,
        status: MediaPlaybackStatus,
        surah_name: Option<&str>,
        reciter_name: Option<&str>,
    ) {
        let next_title = format_window_title(app_name, status, surah_name, reciter_name);
        if next_title == self.last_title && status == self.last_status {
            return;
        }
        self.last_status = status;
        self.last_title = next_title.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(next_title));
    }

    /// Drain any pending hardware/SMTC media control events.
    pub fn poll_events(&self) -> Vec<MediaEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            events.push(ev);
        }
        events
    }

    #[allow(dead_code)]
    pub fn sender(&self) -> Sender<MediaEvent> {
        self.event_tx.clone()
    }
}

impl Default for MediaControls {
    fn default() -> Self {
        Self::new()
    }
}

pub fn format_window_title(
    app_name: &str,
    status: MediaPlaybackStatus,
    surah_name: Option<&str>,
    reciter_name: Option<&str>,
) -> String {
    match (status, surah_name) {
        (MediaPlaybackStatus::Playing, Some(surah)) if !surah.trim().is_empty() => {
            if let Some(reciter) = reciter_name
                && !reciter.trim().is_empty()
            {
                format!("▶ {surah} — {reciter} | {app_name}")
            } else {
                format!("▶ {surah} | {app_name}")
            }
        }
        (MediaPlaybackStatus::Paused, Some(surah)) if !surah.trim().is_empty() => {
            if let Some(reciter) = reciter_name
                && !reciter.trim().is_empty()
            {
                format!("❚❚ {surah} — {reciter} | {app_name}")
            } else {
                format!("❚❚ {surah} | {app_name}")
            }
        }
        _ => app_name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_playing_and_paused_titles() {
        assert_eq!(
            format_window_title(
                "Quran Stream",
                MediaPlaybackStatus::Playing,
                Some("الفاتحة"),
                Some("ياسر الدوسري")
            ),
            "▶ الفاتحة — ياسر الدوسري | Quran Stream"
        );
        assert_eq!(
            format_window_title(
                "Quran Stream",
                MediaPlaybackStatus::Paused,
                Some("الكهف"),
                None
            ),
            "❚❚ الكهف | Quran Stream"
        );
        assert_eq!(
            format_window_title("Quran Stream", MediaPlaybackStatus::Stopped, None, None),
            "Quran Stream"
        );
    }
}
