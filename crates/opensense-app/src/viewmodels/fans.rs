//! Fan mode, Auto's boost, Custom boosts and curves, CoolBoost, the fan table and operating modes. Nothing here talks
//! to the engine: the app sends [`FanControlViewModel::profile`] once a change has settled ([`PUSH_DELAY`]).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use opensense_contract::control::{
    ControlProfile, CurveFanSetting, FanControlMode, FanCurve, ManualFanSetting, ModeKeyAction, PowerLimit,
    anti_throttle, mode_policy,
};
use opensense_contract::hardware::{DustDefenderStart, FanBehavior, FanChip, FanId, FanTable, OperatingMode};
use opensense_contract::monitoring::ThermalLimits;
use opensense_contract::settings::paths;
use serde::{Deserialize, Serialize};

use crate::format;
use crate::localization::{self as l10n, names};
use crate::session::Session;

pub const PUSH_DELAY: Duration = Duration::from_millis(120);

/// A fan's curve; it follows the fan's own chip (CPU fan: CPU, GPU fans: GPU).
#[derive(Clone, Debug, PartialEq)]
pub struct CurveFan {
    pub id: FanId,
    pub chip: FanChip,
    pub name: String,
    pub curve: FanCurve,
    /// Where the chips start slowing down, as the engine last said: the Default preset goes by them.
    pub limits: ThermalLimits,
    /// Current source temperature (°C) for the editor's live marker; NaN when unknown.
    pub live_temperature: f64,
    /// Boost the fan is getting (%); NaN when unknown.
    pub live_percent: f64,
}

impl CurveFan {
    /// Auto's curve for this fan's chip.
    pub fn default_curve(&self) -> FanCurve {
        anti_throttle::for_chip(self.chip, self.limits)
    }
}

/// One fan in Custom mode: a fixed boost, or a boost that follows its curve.
#[derive(Clone, Debug, PartialEq)]
pub struct ManualFan {
    pub id: FanId,
    pub name: String,
    pub curve: CurveFan,
    /// The fixed speed's label: added speed, or the fan's own where Custom speeds are.
    pub percent_header: String,
    pub use_curve: bool,
    pub percent: f64,
}

impl ManualFan {
    pub fn percent_text(&self) -> String {
        format::percent(Some(self.percent))
    }

    fn setting(&self) -> ManualFanSetting {
        ManualFanSetting::new(self.percent.round() as i32, self.use_curve)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OperatingModeOption {
    pub mode: OperatingMode,
    pub name: String,
    pub description: String,
}

/// Every operating mode, in the order they are listed.
pub const ALL_MODES: [OperatingMode; 5] = [
    OperatingMode::Eco,
    OperatingMode::Quiet,
    OperatingMode::Balanced,
    OperatingMode::Performance,
    OperatingMode::Turbo,
];

pub fn option(mode: OperatingMode) -> OperatingModeOption {
    OperatingModeOption {
        mode,
        name: names::operating_mode(mode).to_owned(),
        description: names::operating_mode_description(mode).to_owned(),
    }
}

/// In [`FanControlMode`] order.
pub const FAN_MODES: [FanControlMode; 3] = [FanControlMode::Auto, FanControlMode::Max, FanControlMode::Custom];

/// Our fan profiles, in menu order. Each is Custom mode with the boost curves in [`FanProfiles`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanPreset {
    Balanced,
    Muted,
    Whisper,
    Chill,
}

pub const FAN_PRESETS: [FanPreset; 4] = [
    FanPreset::Balanced,
    FanPreset::Muted,
    FanPreset::Whisper,
    FanPreset::Chill,
];

/// A profile's curves: `[temperature °C, boost %]` points per chip, as `fan-profiles.json` lists them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FanPresetCurves {
    pub cpu: Vec<(i32, i32)>,
    pub gpu: Vec<(i32, i32)>,
}

/// The four profiles' curves, read from `%APPDATA%\OpenSense\fan-profiles.json` (written there on first run so they
/// can be edited without rebuilding). A profile or chip the file leaves out keeps its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FanProfiles {
    pub balanced: FanPresetCurves,
    pub muted: FanPresetCurves,
    pub whisper: FanPresetCurves,
    pub chill: FanPresetCurves,
}

impl Default for FanProfiles {
    fn default() -> Self {
        let curves = |cpu: &[(i32, i32)], gpu: &[(i32, i32)]| FanPresetCurves {
            cpu: cpu.to_vec(),
            gpu: gpu.to_vec(),
        };
        Self {
            // Balanced: 30 % up to 55 °C, a slow rise to 38 % at 65 °C, then steep: 50 % at 70 °C, 78 % at 75 °C,
            // 100 % at 78 °C (CPU and GPU alike).
            balanced: curves(
                &[(55, 30), (65, 38), (70, 50), (75, 78), (78, 100)],
                &[(55, 30), (65, 38), (70, 50), (75, 78), (78, 100)],
            ),
            // Muted: 10 % up to 70 °C, then a convex ramp (20, 50) to 100 % at 75 °C; GPU 10 % up to 65 °C,
            // then (22, 55) to 100 % at 75 °C.
            muted: curves(
                &[(70, 10), (72, 20), (74, 50), (75, 100)],
                &[(65, 10), (69, 22), (73, 55), (75, 100)],
            ),
            // Whisper: 5 % up to 70 °C, then a convex ramp (15, 40) to 100 % at 75 °C; GPU 5 % up to 65 °C,
            // then (15, 45) to 100 % at 75 °C.
            whisper: curves(
                &[(70, 5), (72, 15), (74, 40), (75, 100)],
                &[(65, 5), (69, 15), (73, 45), (75, 100)],
            ),
            // Chill: 50 % to 38 °C → 100 % at 60 °C; GPU 50 % to 49 °C, 60 % at 50 °C → 100 % at 55 °C.
            chill: curves(&[(38, 50), (60, 100)], &[(49, 50), (50, 60), (55, 100)]),
        }
    }
}

impl FanProfiles {
    pub fn path() -> PathBuf {
        paths::user().with_file_name("fan-profiles.json")
    }

    /// The file as it is now; the defaults when it is missing or not valid JSON (logged once).
    pub fn load() -> Self {
        let path = Self::path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str(&text) {
            Ok(profiles) => profiles,
            Err(error) => {
                static WARNED: OnceLock<()> = OnceLock::new();
                if WARNED.set(()).is_ok() {
                    log::error!("Could not read the fan profiles in {}: {error}", path.display());
                }
                Self::default()
            }
        }
    }

    /// Writes the defaults to the file when there is none yet, so there is something to edit.
    pub fn write_default_if_missing() {
        let path = Self::path();
        if path.exists() {
            return;
        }
        if let Some(directory) = path.parent() {
            let _ = std::fs::create_dir_all(directory);
        }
        if let Err(error) = std::fs::write(&path, Self::default().to_text()) {
            log::error!("Could not write {}: {error}", path.display());
        }
    }

    /// Writes the profiles to `fan-profiles.json`, in the same text the defaults use.
    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, self.to_text())?;
        std::fs::rename(&temp, &path)
    }

    /// Stores a curve's points for `chip` in `preset`.
    pub fn set_curve(&mut self, preset: FanPreset, chip: FanChip, curve: &FanCurve) {
        let points: Vec<(i32, i32)> = curve.points().iter().map(|p| (p.temperature, p.percent)).collect();
        let curves = match preset {
            FanPreset::Balanced => &mut self.balanced,
            FanPreset::Muted => &mut self.muted,
            FanPreset::Whisper => &mut self.whisper,
            FanPreset::Chill => &mut self.chill,
        };
        match chip {
            FanChip::Gpu => curves.gpu = points,
            _ => curves.cpu = points,
        }
    }

    /// The profiles as the file shows them: one chip's points per line, so they are easy to edit.
    pub fn to_text(&self) -> String {
        let profiles = self;
        let points = |points: &[(i32, i32)]| {
            let items: Vec<String> = points.iter().map(|(t, p)| format!("[{t}, {p}]")).collect();
            format!("[{}]", items.join(", "))
        };
        let mut text = String::from("{\r\n");
        let entries = [
            ("Balanced", FanPreset::Balanced),
            ("Muted", FanPreset::Muted),
            ("Whisper", FanPreset::Whisper),
            ("Chill", FanPreset::Chill),
        ];
        for (i, (name, preset)) in entries.into_iter().enumerate() {
            let curves = profiles.curves(preset);
            let comma = if i + 1 < entries.len() { "," } else { "" };
            text.push_str(&format!(
                "  \"{name}\": {{\r\n    \"Cpu\": {},\r\n    \"Gpu\": {}\r\n  }}{comma}\r\n",
                points(&curves.cpu),
                points(&curves.gpu)
            ));
        }
        text.push_str("}\r\n");
        text
    }

    fn curves(&self, preset: FanPreset) -> &FanPresetCurves {
        match preset {
            FanPreset::Balanced => &self.balanced,
            FanPreset::Muted => &self.muted,
            FanPreset::Whisper => &self.whisper,
            FanPreset::Chill => &self.chill,
        }
    }

    /// The boost curve (temperature °C → boost %) for a fan cooling `chip`.
    pub fn curve(&self, preset: FanPreset, chip: FanChip) -> FanCurve {
        let pick = |curves: &FanPresetCurves| match chip {
            FanChip::Gpu => curves.gpu.clone(),
            _ => curves.cpu.clone(),
        };
        let points = pick(self.curves(preset));
        if points.is_empty() {
            return FanCurve::from_pairs(&pick(FanProfiles::default().curves(preset)));
        }
        FanCurve::from_pairs(&points)
    }
}

/// The curves being edited for one fan profile in the app, before Save writes them to the file.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileEdit {
    pub preset: FanPreset,
    pub cpu: FanCurve,
    pub gpu: FanCurve,
}

#[derive(Default)]
pub struct FanControlViewModel {
    pub manual_fans: Vec<ManualFan>,
    pub operating_modes: Vec<OperatingModeOption>,
    pub mode: FanControlMode,
    /// The profile whose curves are open in the editor; Save writes them to `fan-profiles.json`.
    pub profile_edit: Option<ProfileEdit>,
    /// Custom speeds are the fans' own, not added to Auto: the engine runs a fan at full speed where Anti-throttle would
    /// boost it, and CoolBoost only changes Auto.
    pub fixed_speeds: bool,
    /// Auto boosts the fans near the chips' limits.
    pub auto_boost_enabled: bool,
    pub has_fans: bool,
    /// Something for the Fans page and the dashboard's cooling card: fans OpenSense drives, or the firmware's
    /// CoolBoost, fan curve or Dust Defender.
    pub cooling_available: bool,
    pub lock_reason: Option<String>,
    pub failsafe: bool,
    pub cool_boost_available: bool,
    pub cool_boost: bool,
    pub fan_table_available: bool,
    /// The embedded controller's fan curve: 0 Standard, 1 Faster, 2 Fastest.
    pub fan_table_index: usize,
    pub operating_modes_available: bool,
    pub operating_mode_index: Option<usize>,
    pub operating_mode_note: Option<String>,
    pub restore_auto_on_exit: bool,
    /// The laptop can run its fans backwards to blow dust out (Dust Defender).
    pub dust_defender_available: bool,
    pub dust_defender_running: bool,
    /// Why the last start didn't happen; cleared when a run starts.
    pub dust_defender_refusal: Option<String>,
    /// The laptop has a Mode key (seen once) and Turbo, so the key can be set to Turbo on and off.
    pub mode_key_available: bool,
    /// In [`ModeKeyAction`] order.
    pub mode_key_index: usize,
    limit: PowerLimit,
    /// The user picked an operating mode since the last push.
    mode_chosen: bool,
    /// The user picked a fan curve since the last push.
    fan_table_chosen: bool,
    /// Counts changes, so only the last one's delayed push sends.
    pub push_generation: u64,
}

impl FanControlViewModel {
    pub fn is_auto(&self) -> bool {
        self.mode == FanControlMode::Auto
    }

    pub fn is_custom(&self) -> bool {
        self.mode == FanControlMode::Custom
    }

    pub fn mode_index(&self) -> usize {
        FAN_MODES.iter().position(|m| *m == self.mode).unwrap_or(0)
    }

    /// The profile the fans run now (from the file as it is now).
    pub fn preset(&self) -> Option<FanPreset> {
        self.preset_in(&FanProfiles::load())
    }

    /// The profile the fans run now: Custom mode with every fan on the profile's curve in `profiles`.
    pub fn preset_in(&self, profiles: &FanProfiles) -> Option<FanPreset> {
        if self.mode != FanControlMode::Custom || self.manual_fans.is_empty() {
            return None;
        }
        FAN_PRESETS.into_iter().find(|preset| {
            self.manual_fans
                .iter()
                .all(|fan| fan.use_curve && fan.curve.curve == profiles.curve(*preset, fan.curve.chip))
        })
    }

    pub fn mode_description(&self) -> &'static str {
        names::fan_mode_description(self.mode, self.fixed_speeds)
    }

    pub fn auto_boost_description(&self) -> &'static str {
        l10n::get(if self.fixed_speeds {
            "Fans_AutoBoostFixed"
        } else {
            "Fans_AutoBoost/Description"
        })
    }

    pub fn cool_boost_description(&self) -> &'static str {
        l10n::get(if self.fixed_speeds {
            "Fans_CoolBoostFixed"
        } else {
            "Fans_CoolBoost/Description"
        })
    }

    /// CoolBoost raises the firmware's own speed, which Auto uses and Custom adds to; Max is full speed anyway.
    pub fn show_cool_boost(&self) -> bool {
        self.cool_boost_available && self.mode != FanControlMode::Max
    }

    /// The fan curve is the firmware's own speed, like CoolBoost's: Auto follows it and Custom adds to it.
    pub fn show_fan_table(&self) -> bool {
        self.fan_table_available && self.mode != FanControlMode::Max
    }

    pub fn operating_mode_description(&self) -> &str {
        self.operating_mode_index
            .and_then(|i| self.operating_modes.get(i))
            .map(|o| o.description.as_str())
            .unwrap_or("")
    }

    pub fn dust_defender_status(&self) -> String {
        if self.dust_defender_running {
            l10n::get("DustDefender_Running").to_owned()
        } else {
            self.dust_defender_refusal
                .clone()
                .unwrap_or_else(|| l10n::get("DustDefender_Description").to_owned())
        }
    }

    /// Once the device session is ready, and whenever it changes.
    pub fn attach(&mut self, session: &Session, limits: ThermalLimits) {
        let caps = session.capabilities();
        let profile = &session.settings().profile;
        let controllable = caps.controllable_fans();
        self.has_fans = !controllable.is_empty();
        self.fixed_speeds = caps.fixed_fan_speeds;
        self.mode = profile.mode;
        self.auto_boost_enabled = profile.auto_boost;

        let percent_header = l10n::get(if caps.fixed_fan_speeds {
            "Fans_SpeedFixed"
        } else {
            "Fans_Boost/Header"
        });
        self.manual_fans = controllable
            .iter()
            .map(|fan| {
                let manual = profile.manual_for(fan.id);
                let name = names::fan(fan.id, &caps.fans).to_owned();
                ManualFan {
                    id: fan.id,
                    curve: CurveFan {
                        id: fan.id,
                        chip: fan.chip,
                        name: name.clone(),
                        curve: profile.curve_for(fan.id).curve,
                        limits,
                        live_temperature: f64::NAN,
                        live_percent: f64::NAN,
                    },
                    name,
                    percent_header: percent_header.to_owned(),
                    use_curve: manual.use_curve,
                    percent: manual.percent as f64,
                }
            })
            .collect();

        self.cool_boost_available = caps.cool_boost;
        self.cool_boost = profile
            .cool_boost
            .or_else(|| session.firmware().and_then(|f| f.cool_boost))
            .unwrap_or(false);

        // A controller where nothing has picked a curve yet runs the standard one.
        self.fan_table_available = caps.fan_table;
        let table = profile
            .fan_table
            .or_else(|| session.firmware().and_then(|f| f.fan_table))
            .unwrap_or(FanTable::Standard);
        self.fan_table_index = (table as usize).saturating_sub(1);

        self.limit = session.latest.as_ref().map(|t| t.power_limit).unwrap_or_default();
        self.list_operating_modes(session);

        self.restore_auto_on_exit = profile.safety.restore_auto_on_exit;
        self.dust_defender_available = caps.dust_defender;
        self.cooling_available =
            self.has_fans || self.cool_boost_available || self.fan_table_available || self.dust_defender_available;
        self.dust_defender_running = session.latest.as_ref().and_then(|t| t.dust_defender_running) == Some(true);
        self.dust_defender_refusal = None;
        self.mode_key_available = caps.mode_key && caps.operating_modes.contains(&OperatingMode::Turbo);
        self.mode_key_index = match profile.mode_key {
            ModeKeyAction::Cycle => 0,
            ModeKeyAction::TurboToggle => 1,
        };
        self.mode_chosen = false;
        self.fan_table_chosen = false;
    }

    /// The modes the power supply allows now, with the one chosen for it selected: on battery the battery mode, else the
    /// AC mode (or, where the supply rules that out, the mode that runs instead).
    fn list_operating_modes(&mut self, session: &Session) {
        let caps = session.capabilities();
        let profile = &session.settings().profile;
        let rules = caps.mode_rules();
        let allowed = mode_policy::allowed(&caps.operating_modes, self.limit, rules);
        self.operating_modes = ALL_MODES
            .iter()
            .filter(|m| allowed.contains(m))
            .map(|m| option(*m))
            .collect();
        self.operating_modes_available = !self.operating_modes.is_empty();
        let shown = mode_policy::target(profile, &caps.operating_modes, self.limit, rules)
            .or_else(|| session.firmware().and_then(|f| f.operating_mode));
        self.operating_mode_index = shown.and_then(|mode| self.operating_modes.iter().position(|o| o.mode == mode));
        self.operating_mode_note = match self.limit {
            PowerLimit::Battery => Some(l10n::get("OperatingMode_BatteryModeNote").to_owned()),
            PowerLimit::LowBattery => Some(l10n::get("OperatingMode_LowBatteryNote").to_owned()),
            PowerLimit::Adapter => Some(l10n::get("OperatingMode_AdapterNote").to_owned()),
            PowerLimit::None => None,
        };
    }

    /// A new sample; true when the operating mode list changed with the power supply.
    pub fn on_telemetry(&mut self, session: &Session) -> bool {
        let Some(t) = session.latest.as_ref() else { return false };
        self.lock_reason = t.fan_lock.map(|reason| names::fan_lock(reason).to_owned());
        self.failsafe = t.failsafe;
        self.dust_defender_running = t.dust_defender_running == Some(true);
        let mut listed = false;
        if t.power_limit != self.limit {
            self.limit = t.power_limit;
            self.list_operating_modes(session);
            listed = true;
        }
        for manual in &mut self.manual_fans {
            let curve = &mut manual.curve;
            // As the engine does: a sleeping GPU has no temperature; one without a sensor follows the CPU.
            let temperature = if curve.chip == FanChip::Gpu {
                t.gpu_temperature
                    .or(if t.gpu_asleep { None } else { t.cpu_temperature })
            } else {
                t.cpu_temperature
            };
            curve.live_temperature = temperature.unwrap_or(f64::NAN);
            curve.limits = t.limits;
            curve.live_percent = match t.fan(curve.id) {
                Some(fan) if fan.behavior == FanBehavior::Max => 100.0,
                Some(fan) => fan.boost_percent.unwrap_or(0) as f64,
                None => f64::NAN,
            };
        }
        listed
    }

    // User changes; each returns the push generation to schedule, or None if unchanged.

    fn changed(&mut self) -> u64 {
        self.push_generation += 1;
        self.push_generation
    }

    pub fn set_mode(&mut self, mode: FanControlMode) -> Option<u64> {
        if self.mode == mode {
            return None;
        }
        self.mode = mode;
        Some(self.changed())
    }

    /// Switches the fans to a profile: Custom mode, every fan following its chip's curve in the file as it is now.
    pub fn set_preset(&mut self, preset: FanPreset) -> Option<u64> {
        self.profile_edit = None;
        self.set_preset_in(preset, &FanProfiles::load())
    }

    fn set_preset_in(&mut self, preset: FanPreset, profiles: &FanProfiles) -> Option<u64> {
        if self.manual_fans.is_empty() || self.preset_in(profiles) == Some(preset) {
            return None;
        }
        for fan in &mut self.manual_fans {
            fan.use_curve = true;
            fan.curve.curve = profiles.curve(preset, fan.curve.chip);
        }
        self.mode = FanControlMode::Custom;
        Some(self.changed())
    }

    /// Opens the profile editor on the profile the fans run now, with the curves the file has.
    pub fn edit_profile(&mut self) -> bool {
        let Some(preset) = self.preset() else {
            return false;
        };
        let profiles = FanProfiles::load();
        self.profile_edit = Some(ProfileEdit {
            preset,
            cpu: profiles.curve(preset, FanChip::Cpu),
            gpu: profiles.curve(preset, FanChip::Gpu),
        });
        true
    }

    /// A curve the user changed in the profile editor.
    pub fn set_profile_curve(&mut self, chip: FanChip, curve: FanCurve) -> bool {
        let Some(edit) = self.profile_edit.as_mut() else {
            return false;
        };
        let slot = match chip {
            FanChip::Gpu => &mut edit.gpu,
            _ => &mut edit.cpu,
        };
        if *slot == curve {
            return false;
        }
        *slot = curve;
        true
    }

    pub fn cancel_profile_edit(&mut self) {
        self.profile_edit = None;
    }

    /// Writes the edited curves to `fan-profiles.json` and has the fans run them; the push generation, if the
    /// engine still has the old curves.
    pub fn save_profile(&mut self) -> Option<u64> {
        let edit = self.profile_edit.take()?;
        let mut profiles = FanProfiles::load();
        profiles.set_curve(edit.preset, FanChip::Cpu, &edit.cpu);
        profiles.set_curve(edit.preset, FanChip::Gpu, &edit.gpu);
        if let Err(error) = profiles.save() {
            log::error!("Could not save {}: {error}", FanProfiles::path().display());
        }
        self.set_preset(edit.preset)
    }

    pub fn set_auto_boost(&mut self, on: bool) -> Option<u64> {
        (self.auto_boost_enabled != on).then(|| {
            self.auto_boost_enabled = on;
            self.changed()
        })
    }

    pub fn set_cool_boost(&mut self, on: bool) -> Option<u64> {
        (self.cool_boost != on).then(|| {
            self.cool_boost = on;
            self.changed()
        })
    }

    pub fn set_fan_table(&mut self, index: usize) -> Option<u64> {
        (self.fan_table_index != index).then(|| {
            self.fan_table_index = index;
            self.fan_table_chosen = true;
            self.changed()
        })
    }

    pub fn set_operating_mode(&mut self, index: usize) -> Option<u64> {
        (self.operating_mode_index != Some(index) && index < self.operating_modes.len()).then(|| {
            self.operating_mode_index = Some(index);
            self.mode_chosen = true;
            self.changed()
        })
    }

    pub fn set_mode_key(&mut self, index: usize) -> Option<u64> {
        (self.mode_key_index != index).then(|| {
            self.mode_key_index = index;
            self.changed()
        })
    }

    pub fn set_restore_auto_on_exit(&mut self, on: bool) -> Option<u64> {
        (self.restore_auto_on_exit != on).then(|| {
            self.restore_auto_on_exit = on;
            self.changed()
        })
    }

    pub fn set_fan_kind(&mut self, fan: usize, use_curve: bool) -> Option<u64> {
        let manual = self.manual_fans.get_mut(fan)?;
        if manual.use_curve == use_curve {
            return None;
        }
        manual.use_curve = use_curve;
        Some(self.changed())
    }

    pub fn set_fan_percent(&mut self, fan: usize, percent: f64) -> Option<u64> {
        let manual = self.manual_fans.get_mut(fan)?;
        if manual.percent == percent {
            return None;
        }
        manual.percent = percent;
        Some(self.changed())
    }

    pub fn set_curve(&mut self, fan: usize, curve: FanCurve) -> Option<u64> {
        let manual = self.manual_fans.get_mut(fan)?;
        if manual.curve.curve == curve {
            return None;
        }
        manual.curve.curve = curve;
        Some(self.changed())
    }

    /// The Default preset: Auto's curve for the fan's chip.
    pub fn apply_default_curve(&mut self, fan: usize) -> Option<u64> {
        let curve = self.manual_fans.get(fan)?.curve.default_curve();
        self.set_curve(fan, curve)
    }

    pub fn dust_defender_started(&mut self, result: DustDefenderStart) {
        self.dust_defender_refusal = match result {
            DustDefenderStart::Busy => Some(l10n::get("DustDefender_Busy").to_owned()),
            DustDefenderStart::Failed => Some(l10n::get("DustDefender_Failed").to_owned()),
            _ => None,
        };
        if matches!(result, DustDefenderStart::Started | DustDefenderStart::Running) {
            self.dust_defender_running = true;
        }
    }

    /// The profile to send for change `generation`; `None` when a later change will send its own.
    pub fn profile(&mut self, generation: u64, current: &ControlProfile) -> Option<ControlProfile> {
        if generation != self.push_generation {
            return None;
        }
        let mut profile = current.clone();
        profile.mode = self.mode;
        profile.auto_boost = self.auto_boost_enabled;
        profile.manual = self.manual_fans.iter().map(|f| (f.id, f.setting())).collect();
        profile.curves = self
            .manual_fans
            .iter()
            .map(|f| (f.id, CurveFanSetting::new(f.curve.curve.clone())))
            .collect();
        if self.cool_boost_available {
            profile.cool_boost = Some(self.cool_boost);
        }
        // Only a curve the user picked is written: until then the firmware keeps its own.
        if self.fan_table_chosen && self.fan_table_available {
            profile.fan_table = FanTable::from_number(self.fan_table_index as i64 + 1).or(current.fan_table);
        }
        if self.mode_key_available {
            profile.mode_key = if self.mode_key_index == 1 {
                ModeKeyAction::TurboToggle
            } else {
                ModeKeyAction::Cycle
            };
        }
        profile.safety.restore_auto_on_exit = self.restore_auto_on_exit;
        // Only a mode the user picked is stored: the list shows what runs, which the supply may have chosen instead.
        if self.mode_chosen
            && let Some(chosen) = self
                .operating_mode_index
                .and_then(|i| self.operating_modes.get(i))
                .map(|o| o.mode)
        {
            if self.limit == PowerLimit::Battery {
                profile.battery_operating_mode = Some(chosen);
            } else {
                profile.operating_mode = Some(chosen);
            }
        }
        self.mode_chosen = false;
        self.fan_table_chosen = false;
        Some(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manual_fan(id: FanId, chip: FanChip) -> ManualFan {
        ManualFan {
            id,
            name: "test".into(),
            curve: CurveFan {
                id,
                chip,
                name: "test".into(),
                curve: FanCurve::default(),
                limits: ThermalLimits::DEFAULT,
                live_temperature: f64::NAN,
                live_percent: f64::NAN,
            },
            percent_header: String::new(),
            use_curve: false,
            percent: 30.0,
        }
    }

    fn view_model() -> FanControlViewModel {
        FanControlViewModel {
            manual_fans: vec![
                manual_fan(FanId::Cpu, FanChip::Cpu),
                manual_fan(FanId::Gpu, FanChip::Gpu),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn presets_are_listed_in_menu_order_with_distinct_curves() {
        assert_eq!(
            FAN_PRESETS,
            [
                FanPreset::Balanced,
                FanPreset::Muted,
                FanPreset::Whisper,
                FanPreset::Chill
            ]
        );
        let profiles = FanProfiles::default();
        for chip in [FanChip::Cpu, FanChip::Gpu] {
            for (i, preset) in FAN_PRESETS.iter().enumerate() {
                for other in &FAN_PRESETS[i + 1..] {
                    assert_ne!(profiles.curve(*preset, chip), profiles.curve(*other, chip));
                }
            }
        }
    }

    #[test]
    fn selecting_a_preset_sets_custom_mode_with_its_curves() {
        let profiles = FanProfiles::default();
        let mut fans = view_model();
        assert_eq!(fans.preset_in(&profiles), None);
        assert!(fans.set_preset_in(FanPreset::Chill, &profiles).is_some());
        assert_eq!(fans.mode, FanControlMode::Custom);
        assert_eq!(fans.preset_in(&profiles), Some(FanPreset::Chill));
        assert!(fans.manual_fans.iter().all(|fan| fan.use_curve));
        assert_eq!(
            fans.manual_fans[0].curve.curve,
            profiles.curve(FanPreset::Chill, FanChip::Cpu)
        );
        assert_eq!(
            fans.manual_fans[1].curve.curve,
            profiles.curve(FanPreset::Chill, FanChip::Gpu)
        );

        // Asking for the same profile again changes nothing.
        assert!(fans.set_preset_in(FanPreset::Chill, &profiles).is_none());
        assert!(fans.set_preset_in(FanPreset::Muted, &profiles).is_some());
        assert_eq!(fans.preset_in(&profiles), Some(FanPreset::Muted));

        // Editing a curve leaves the profiles; Auto is not one either.
        fans.set_curve(0, FanCurve::from_pairs(&[(40, 20), (80, 100)]));
        assert_eq!(fans.preset_in(&profiles), None);
        assert!(fans.set_preset_in(FanPreset::Balanced, &profiles).is_some());
        fans.set_mode(FanControlMode::Auto);
        assert_eq!(fans.preset_in(&profiles), None);
    }

    #[test]
    fn profiles_come_from_json_and_keep_defaults_for_what_is_left_out() {
        let defaults = FanProfiles::default();
        let parsed: FanProfiles = serde_json::from_str(r#"{ "Balanced": { "Cpu": [[40, 20], [70, 100]] } }"#).unwrap();
        assert_eq!(
            parsed.curve(FanPreset::Balanced, FanChip::Cpu),
            FanCurve::from_pairs(&[(40, 20), (70, 100)])
        );
        // The GPU curve and the other profiles the file leaves out stay at their defaults.
        assert_eq!(
            parsed.curve(FanPreset::Balanced, FanChip::Gpu),
            defaults.curve(FanPreset::Balanced, FanChip::Gpu)
        );
        assert_eq!(
            parsed.curve(FanPreset::Chill, FanChip::Cpu),
            defaults.curve(FanPreset::Chill, FanChip::Cpu)
        );
        // The text the app writes reads back as the same profiles.
        assert_eq!(
            serde_json::from_str::<FanProfiles>(&FanProfiles::default().to_text()).unwrap(),
            defaults
        );
    }

    #[test]
    fn the_editor_edits_one_preset_and_the_text_round_trips() {
        let profiles = FanProfiles::default();
        let mut edited = profiles.clone();
        let curve = FanCurve::from_pairs(&[(55, 30), (78, 100)]);
        edited.set_curve(FanPreset::Balanced, FanChip::Cpu, &curve);
        assert_eq!(edited.curve(FanPreset::Balanced, FanChip::Cpu), curve);
        assert_eq!(
            edited.curve(FanPreset::Balanced, FanChip::Gpu),
            profiles.curve(FanPreset::Balanced, FanChip::Gpu)
        );
        assert_eq!(
            edited.curve(FanPreset::Muted, FanChip::Cpu),
            profiles.curve(FanPreset::Muted, FanChip::Cpu)
        );
        let back: FanProfiles = serde_json::from_str(&edited.to_text()).unwrap();
        assert_eq!(back, edited);
    }

    #[test]
    fn the_profile_editor_tracks_and_cancels_changes() {
        let profiles = FanProfiles::default();
        let mut fans = view_model();
        assert!(!fans.edit_profile());
        fans.profile_edit = Some(ProfileEdit {
            preset: FanPreset::Chill,
            cpu: profiles.curve(FanPreset::Chill, FanChip::Cpu),
            gpu: profiles.curve(FanPreset::Chill, FanChip::Gpu),
        });
        let edited = FanCurve::from_pairs(&[(40, 55), (58, 100)]);
        assert!(fans.set_profile_curve(FanChip::Cpu, edited.clone()));
        assert!(!fans.set_profile_curve(FanChip::Cpu, edited.clone()));
        assert_eq!(fans.profile_edit.as_ref().unwrap().cpu, edited);
        assert_eq!(
            fans.profile_edit.as_ref().unwrap().gpu,
            profiles.curve(FanPreset::Chill, FanChip::Gpu)
        );
        fans.cancel_profile_edit();
        assert!(fans.profile_edit.is_none());
        assert!(!fans.set_profile_curve(FanChip::Cpu, edited));
    }
}
