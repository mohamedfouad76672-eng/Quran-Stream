//! Tiny best-effort network helpers (Wi-Fi detection for the download guard).

/// Returns `Some(true)` when a Wi-Fi interface is connected, `Some(false)`
/// when a Wi-Fi adapter exists but is not connected, and `None` when the
/// connection type cannot be determined (for example no WLAN service).
pub fn wifi_connected() -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("netsh")
            .args(["wlan", "show", "interfaces"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let mut saw_state = false;
        for line in text.lines() {
            let line = line.trim();
            let is_state = line.starts_with("state")
                || line.starts_with("الحالة")
                || line.starts_with("الحاله");
            if !is_state {
                continue;
            }
            saw_state = true;
            let rest = line.split([':', '：']).nth(1).unwrap_or("").trim();
            if rest.contains("disconnected")
                || rest.contains("غير متصل")
                || rest.contains("غير متّصل")
            {
                return Some(false);
            }
            if rest.contains("connected") || rest.contains("متصل") || rest.contains("متّصل")
            {
                return Some(true);
            }
        }
        if saw_state {
            // netsh returned interface data without a connected Wi-Fi state.
            Some(false)
        } else {
            // No WLAN interface / service on this machine.
            None
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}
