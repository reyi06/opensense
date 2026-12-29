//! The CPU modes, in menu order: Away, Auto, Max. They set Windows' "Maximum processor state"
//! (`PROCTHROTTLEMAX`) on the active power plan, as the old AFK tray did: Away caps it at 40 % (90 % while the local
//! Bedrock server has players) and closes the configured apps; Auto leaves 99 % (no turbo) until the CPU is busier
//! than 40 % and drops back below 30 %; Max keeps 100 %. The mode and what Away replaced are kept between runs in
//! `%APPDATA%\OpenSense\cpu-mode.json`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use opensense_contract::settings::{SettingsStore, paths};
use serde::{Deserialize, Serialize};

/// `CREATE_NO_WINDOW` for the powercfg calls.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AWAY_CAP_NO_PLAYERS: u32 = 40;
const AWAY_CAP_PLAYERS: u32 = 90;
const IDLE_PERCENT: u32 = 99;
const BOOST_PERCENT: u32 = 100;
const BOOST_ABOVE_USAGE: f64 = 40.0;
const DROP_BELOW_USAGE: f64 = 30.0;
/// How often Away asks the Bedrock server whether players are online.
pub const AWAY_POLL: Duration = Duration::from_secs(3);
const BEDROCK_JOIN: &str = "127.0.0.1:19142";
const BEDROCK_TIMEOUT: Duration = Duration::from_millis(500);

/// Apps Away closes, without `.exe` (the old tray's `config.json`).
const CLOSE_APPS: &[&str] = &[
    "msedge",
    "chrome",
    "brave",
    "firefox",
    "opera",
    "Discord",
    "Spotify",
    "Steam",
    "steamwebhelper",
    "Canva",
    "copilotapp",
    "copilotapphost",
    "CopilotNative",
    "BlueStacksServices",
    "BlueStacks",
    "HD-Player",
    "ms-teams",
    "Teams",
    "Telegram",
    "WhatsApp",
    "Zoom",
    "EpicGamesLauncher",
    "LeagueClient",
    "LeagueClientUx",
    "RiotClientServices",
    "RiotClientUx",
    "Lunar Client",
    "MinecraftLauncher",
    "SystemSettings",
];

/// Processes Away never closes; a trailing `*` matches any suffix.
const PROTECTED: &[&str] = &[
    "explorer",
    "pwsh",
    "powershell",
    "NitroSense",
    "opencode*",
    "docker*",
    "com.docker.*",
    "wsl*",
    "vmmem*",
    "tailscale*",
    "Sunshine*",
    "playit*",
    "node",
    "sshd",
    "postgres*",
    "anydesk*",
    "TeamViewer*",
    "RustDesk*",
    "msrdc",
    "mstsc",
    "ThrottleStop*",
];

/// Menu order.
pub const CPU_MODES: [CpuMode; 3] = [CpuMode::Away, CpuMode::Auto, CpuMode::Max];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuMode {
    Away,
    #[default]
    Auto,
    Max,
}

impl CpuMode {
    pub fn index(self) -> usize {
        CPU_MODES.iter().position(|m| *m == self).unwrap_or(0)
    }
}

/// Persisted between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CpuModeState {
    pub mode: CpuMode,
    /// Maximum processor state (AC, DC) before Away took over.
    pub prev_ac: u32,
    pub prev_dc: u32,
    /// Away's tier: `"players"` (Bedrock players online) or `"better"` (none).
    pub tier: String,
    /// Auto's guard: turbo allowed now; `None` until the first reading.
    pub boost_high: Option<bool>,
}

impl Default for CpuModeState {
    fn default() -> Self {
        Self {
            mode: CpuMode::Auto,
            prev_ac: 100,
            prev_dc: 100,
            tier: String::new(),
            boost_high: None,
        }
    }
}

pub struct CpuModeService {
    store: SettingsStore<CpuModeState>,
    state: CpuModeState,
}

impl CpuModeService {
    pub fn load() -> Self {
        let store = SettingsStore::new(paths::user().with_file_name("cpu-mode.json"));
        let state = store.load();
        Self { store, state }
    }

    pub fn mode(&self) -> CpuMode {
        self.state.mode
    }

    /// Applies the saved mode again when the app starts (Windows keeps the last cap; this puts it back in step).
    pub fn resume(&mut self) {
        match self.state.mode {
            CpuMode::Away => self.apply_away_cap(),
            CpuMode::Auto => self.state.boost_high = None,
            CpuMode::Max => {
                set_cap(BOOST_PERCENT, BOOST_PERCENT);
            }
        }
        self.save();
    }

    /// The user picked `mode`: puts the cap where the new mode wants it. `cpu_usage` is the latest reading, if any.
    pub fn set_mode(&mut self, mode: CpuMode, cpu_usage: Option<f64>) {
        if self.state.mode == mode {
            return;
        }
        let leaving_away = self.state.mode == CpuMode::Away;
        if leaving_away {
            set_cap(self.state.prev_ac, self.state.prev_dc);
            self.state.tier.clear();
        }
        self.state.mode = mode;
        match mode {
            CpuMode::Away => {
                let (ac, dc) = read_cap();
                self.state.prev_ac = ac;
                self.state.prev_dc = dc;
                self.state.boost_high = None;
                self.state.tier = tier_for(bedrock_players()).to_owned();
                self.apply_away_cap();
                close_apps();
            }
            CpuMode::Auto => {
                self.state.boost_high = None;
                self.guard(cpu_usage);
            }
            CpuMode::Max => {
                self.state.boost_high = Some(true);
                set_cap(BOOST_PERCENT, BOOST_PERCENT);
            }
        }
        self.save();
    }

    /// Auto's guard, fed with every telemetry reading (percent). Away and Max ignore it.
    pub fn on_telemetry(&mut self, cpu_usage: Option<f64>) {
        if self.state.mode == CpuMode::Auto {
            self.guard(cpu_usage);
        }
    }

    /// The Bedrock server's answer (players online) while Away: switches the cap between its two tiers.
    pub fn apply_players(&mut self, players: u32) {
        if self.state.mode != CpuMode::Away {
            return;
        }
        let tier = tier_for(players);
        if self.state.tier != tier {
            self.state.tier = tier.to_owned();
            self.apply_away_cap();
            self.save();
        }
    }

    fn guard(&mut self, cpu_usage: Option<f64>) {
        let Some(usage) = cpu_usage else { return };
        let high = next_boost(self.state.boost_high, usage);
        if self.state.boost_high == Some(high) {
            return;
        }
        let percent = if high { BOOST_PERCENT } else { IDLE_PERCENT };
        set_cap(percent, percent);
        self.state.boost_high = Some(high);
        self.save();
    }

    fn apply_away_cap(&mut self) {
        let percent = if self.state.tier == "players" {
            AWAY_CAP_PLAYERS
        } else {
            AWAY_CAP_NO_PLAYERS
        };
        set_cap(percent, percent);
    }

    fn save(&self) {
        if let Err(error) = self.store.save(&self.state) {
            log::error!(
                "Could not save the CPU mode to {}: {error}",
                self.store.path().display()
            );
        }
    }
}

fn tier_for(players: u32) -> &'static str {
    if players >= 1 { "players" } else { "better" }
}

/// Auto's hysteresis: above [`BOOST_ABOVE_USAGE`] turbo is allowed, below [`DROP_BELOW_USAGE`] it is not.
fn next_boost(current: Option<bool>, usage: f64) -> bool {
    match current {
        Some(_) if usage > BOOST_ABOVE_USAGE => true,
        Some(_) if usage < DROP_BELOW_USAGE => false,
        Some(high) => high,
        None => usage > BOOST_ABOVE_USAGE,
    }
}

fn powercfg(args: &[&str]) -> bool {
    Command::new("powercfg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Sets "Maximum processor state" on AC and DC of the active plan, and makes the plan take it.
fn set_cap(ac: u32, dc: u32) -> bool {
    let ac = ac.min(100).to_string();
    let dc = dc.min(100).to_string();
    let written = powercfg(&[
        "setacvalueindex",
        "SCHEME_CURRENT",
        "SUB_PROCESSOR",
        "PROCTHROTTLEMAX",
        &ac,
    ]) && powercfg(&[
        "setdcvalueindex",
        "SCHEME_CURRENT",
        "SUB_PROCESSOR",
        "PROCTHROTTLEMAX",
        &dc,
    ]);
    let active = powercfg(&["setactive", "SCHEME_CURRENT"]);
    if !written || !active {
        log::error!("Could not set the maximum processor state to {ac}% AC / {dc}% DC");
    }
    written && active
}

/// The active plan's maximum processor state (AC, DC); 100 when it cannot be read.
pub fn read_cap() -> (u32, u32) {
    let Ok(output) = Command::new("powercfg")
        .args(["query", "SCHEME_CURRENT", "SUB_PROCESSOR", "PROCTHROTTLEMAX"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return (100, 100);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    (
        hex_index(&text, "Current AC Power Setting Index").unwrap_or(100),
        hex_index(&text, "Current DC Power Setting Index").unwrap_or(100),
    )
}

fn hex_index(text: &str, label: &str) -> Option<u32> {
    let line = text.lines().find(|line| line.contains(label))?;
    u32::from_str_radix(line.split("0x").nth(1)?.trim(), 16).ok()
}

/// Players on the local Bedrock server (`/v1/join`); 0 when it is down or unreachable.
pub fn bedrock_players() -> u32 {
    let Some(address) = BEDROCK_JOIN.parse::<SocketAddr>().ok() else {
        return 0;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&address, BEDROCK_TIMEOUT) else {
        return 0;
    };
    let _ = stream.set_read_timeout(Some(BEDROCK_TIMEOUT));
    let _ = stream.set_write_timeout(Some(BEDROCK_TIMEOUT));
    if stream
        .write_all(b"GET /v1/join HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return 0;
    }
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    while response.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => response.extend_from_slice(&chunk[..read]),
        }
    }
    players_in(&String::from_utf8_lossy(&response))
}

/// The `"players":N` number in the server's answer.
fn players_in(response: &str) -> u32 {
    let Some(at) = response.find("\"players\"") else {
        return 0;
    };
    let rest = &response[at + "\"players\"".len()..];
    let Some(colon) = rest.find(':') else {
        return 0;
    };
    rest[colon + 1..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

/// Ends the configured apps: the close list, less the protected ones, never OpenSense itself.
fn close_apps() {
    let own = std::process::id();
    for (pid, exe) in processes() {
        if pid == own {
            continue;
        }
        let stem = exe.strip_suffix(".exe").unwrap_or(&exe);
        if PROTECTED.iter().any(|pattern| matches_name(stem, pattern)) {
            continue;
        }
        if CLOSE_APPS.iter().any(|name| name.eq_ignore_ascii_case(stem)) {
            terminate(pid);
        }
    }
}

fn matches_name(name: &str, pattern: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let pattern = pattern.to_ascii_lowercase();
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == pattern,
    }
}

/// Every process's (pid, exe file name).
fn processes() -> Vec<(u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    let mut found = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                found.push((entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..end])));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    found
}

fn terminate(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    unsafe {
        let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
            return;
        };
        let _ = TerminateProcess(process, 1);
        let _ = CloseHandle(process);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_come_from_the_join_answer() {
        assert_eq!(players_in("{\"players\": 3, \"ok\": true}"), 3);
        assert_eq!(players_in("{\"players\":0}"), 0);
        assert_eq!(players_in("HTTP/1.1 200 OK\r\n\r\n{\"players\":12}"), 12);
        assert_eq!(players_in("{\"online\":2}"), 0);
        assert_eq!(players_in(""), 0);
    }

    #[test]
    fn guard_has_hysteresis() {
        // Unknown before the first reading: turbo only above the boost threshold.
        assert!(!next_boost(None, 35.0));
        assert!(next_boost(None, 45.0));
        // Between the thresholds it holds what it had.
        assert!(next_boost(Some(true), 35.0));
        assert!(!next_boost(Some(false), 35.0));
        assert!(!next_boost(Some(true), 29.0));
        assert!(next_boost(Some(false), 41.0));
        assert!(next_boost(Some(true), 30.0));
        assert!(!next_boost(Some(false), 40.0));
    }

    #[test]
    fn away_keeps_protected_processes() {
        assert!(matches_name("opencode-cli", "opencode*"));
        assert!(matches_name("Node", "node"));
        assert!(!matches_name("chrome", "node"));
        assert!(matches_name("com.docker.backend", "com.docker.*"));
        assert!(PROTECTED.iter().any(|p| matches_name("pwsh", p)));
        assert!(CLOSE_APPS.iter().any(|c| c.eq_ignore_ascii_case("msedge")));
        assert!(PROTECTED.iter().all(|p| !matches_name("msedge", p)));
    }

    #[test]
    fn caps_are_spread_by_tier() {
        assert_eq!(tier_for(0), "better");
        assert_eq!(tier_for(1), "players");
    }
}
