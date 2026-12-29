//! The Fans page: the fan mode, each fan, Auto's boost, CoolBoost, the fan table, Dust Defender, Custom's per-fan
//! boosts and curves, and handing the fans back when OpenSense stops.

use windows_reactor::*;

use opensense_contract::control::{CurvePoint, FanControlMode, FanCurve};
use opensense_contract::hardware::FanChip;

use crate::app::{FansMsg, Model, Msg, SystemMsg};
use crate::controls::fan_curve_editor::{CurveEditorInput, FanCurveEditor};
use crate::controls::fan_rotor::{FanRotor, FanRotorInput};
use crate::controls::segmented::{Segment, Segmented};
use crate::controls::settings_card::SettingsCard;
use crate::controls::slider_ticks;
use crate::controls::tile_grid;
use crate::format;
use crate::localization::{self as l10n, names};
use crate::services::cpu_mode::CPU_MODES;
use crate::shell::window::MainWindow;
use crate::theme::{self, Theme};
use crate::viewmodels::fans::{FAN_MODES, FAN_PRESETS, FanPreset, FanProfiles, ManualFan};
use crate::viewmodels::monitor::FanReading;

const MIN_COLUMN_WIDTH: f64 = 260.0;

pub fn view(model: &Model, theme: Theme, animate_boost: bool, cx: &mut ViewContext<MainWindow>) -> Vec<View> {
    let fans = &model.fans;
    let width = model.page_width();
    let mut children: Vec<View> = vec![
        theme::page_title(l10n::get("Fans_Title/Text")).into(),
        mode_card(model, theme, cx),
        profile_card(model, theme, cx),
    ];

    let tiles: Vec<(String, View)> = model
        .monitor
        .fans
        .iter()
        .map(|fan| {
            (
                format!("fan-{}", fan.id.name()),
                fan_tile(fan, model, theme, animate_boost),
            )
        })
        .collect();
    if !tiles.is_empty() {
        children.push(tile_grid::view(tiles, width, MIN_COLUMN_WIDTH));
    }

    if let Some(reason) = &fans.lock_reason {
        children.push(
            InfoBar::new()
                .message(reason)
                .severity(InfoBarSeverity::Informational)
                .is_closable(false)
                .is_open(true)
                .into(),
        );
    }

    // Auto: the firmware, boosted along a fixed curve when it gets hot (full speed where Custom speeds are the fans' own).
    if fans.is_auto() {
        let switch = theme::toggle(fans.auto_boost_enabled).on_toggled(crate::app::sync_callback(cx, |on: bool| {
            Msg::Fans(FansMsg::AutoBoost(on))
        }));
        children.push(
            SettingsCard::new("\u{EA18}", l10n::get("Fans_AutoBoost/Header"))
                .description(fans.auto_boost_description())
                .content(switch)
                .view(theme, width),
        );
    }
    // CoolBoost raises the firmware's own speed: Auto uses it, Custom adds to it (unless Custom speeds are the fans' own).
    if fans.show_cool_boost() {
        let switch = theme::toggle(fans.cool_boost).on_toggled(crate::app::sync_callback(cx, |on: bool| {
            Msg::Fans(FansMsg::CoolBoost(on))
        }));
        children.push(
            SettingsCard::new("\u{E9CA}", "CoolBoost")
                .description(fans.cool_boost_description())
                .content(switch)
                .view(theme, width),
        );
    }
    // The embedded controller's own fan curve (Acer's software picks it with the GPU overclock level).
    if fans.show_fan_table() {
        let names: Vec<String> = [
            "Fans_FanTableStandard/Content",
            "Fans_FanTableFaster/Content",
            "Fans_FanTableFastest/Content",
        ]
        .iter()
        .map(|key| l10n::get(key).to_owned())
        .collect();
        let current = fans.fan_table_index;
        let combo = ComboBox::new()
            .items_source(names)
            .selected_index(Some(current))
            .min_width(160.0)
            .on_selection_changed(crate::app::sync_callback(cx, move |index: Option<usize>| {
                Msg::Fans(FansMsg::FanTable(index.unwrap_or(current)))
            }));
        children.push(
            SettingsCard::new("\u{E9D9}", l10n::get("Fans_FanTable/Header"))
                .description(l10n::get("Fans_FanTable/Description"))
                .content(combo)
                .view(theme, width),
        );
    }
    // Dust Defender: the firmware runs the fans backwards for a moment; fan control waits meanwhile.
    if fans.dust_defender_available {
        let mut controls: Vec<View> = Vec::new();
        if fans.dust_defender_running {
            controls.push(ProgressRing::new().is_active(true).width(20.0).height(20.0).into());
        }
        controls.push(
            Button::new()
                .content(TextBlock::new().text(l10n::get("Fans_CleanNow/Content")))
                .on_click(cx.message(Msg::Fans(FansMsg::CleanFans)))
                .into(),
        );
        children.push(
            SettingsCard::new("\u{EA99}", "DustDefender")
                .description(fans.dust_defender_status())
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(12.0)
                        .children(controls),
                )
                .view(theme, width),
        );
    }

    // Custom: per fan, a fixed boost or a curve.
    if fans.is_custom() && !fans.manual_fans.is_empty() {
        let fahrenheit = model.monitor.use_fahrenheit;
        let cards: Vec<View> = fans
            .manual_fans
            .iter()
            .enumerate()
            .map(|(i, fan)| manual_card(i, fan, fahrenheit, theme, cx))
            .collect();
        children.push(StackPanel::new().spacing(16.0).children(cards).into());
    }

    children.push(theme::section_header(l10n::get("Fans_Safety/Text")).into());
    let switch = theme::toggle(fans.restore_auto_on_exit).on_toggled(crate::app::sync_callback(cx, |on: bool| {
        Msg::Fans(FansMsg::RestoreAutoOnExit(on))
    }));
    children.push(
        SettingsCard::new("\u{E7E8}", l10n::get("Fans_HandBack/Header"))
            .description(l10n::get("Fans_HandBack/Description"))
            .content(switch)
            .view(theme, width),
    );
    // The cooling and performance cards live here; the dashboard is the instrument panel.
    children.push(controls(model, theme, cx));
    children
}

fn mode_card(model: &Model, theme: Theme, cx: &mut ViewContext<MainWindow>) -> View {
    let fans = &model.fans;
    let segments: Vec<Segment> = FAN_MODES
        .iter()
        .map(|mode| Segment::text(names::fan_mode(*mode)))
        .collect();
    let modes = Segmented {
        segments: &segments,
        selected: Some(fans.mode_index()),
        enabled: fans.has_fans,
        stretch: true,
        theme,
    }
    .view(|i| cx.message(Msg::Fans(FansMsg::Mode(FAN_MODES[i]))));
    theme::card(theme)
        .content(
            StackPanel::new()
                .spacing(10.0)
                .children((modes, theme::caption_muted(fans.mode_description(), theme))),
        )
        .into()
}

/// The fan profiles, in menu order: its own card, apart from the firmware modes above. Their curves come from
/// `fan-profiles.json`, read as it is now.
fn profile_card(model: &Model, theme: Theme, cx: &mut ViewContext<MainWindow>) -> View {
    let fans = &model.fans;
    let profiles = FanProfiles::load();
    let active = fans.preset_in(&profiles);
    let segments: Vec<Segment> = FAN_PRESETS
        .iter()
        .map(|preset| Segment::text(names::fan_preset(*preset)))
        .collect();
    let presets = Segmented {
        segments: &segments,
        selected: active.and_then(|preset| FAN_PRESETS.iter().position(|p| *p == preset)),
        enabled: fans.has_fans,
        stretch: true,
        theme,
    }
    .view(|i| cx.message(Msg::Fans(FansMsg::Preset(FAN_PRESETS[i]))));
    let mut children: Vec<View> = vec![theme::subtitle(l10n::get("Fans_Profile/Header")).into(), presets.into()];
    if let Some(edit) = &fans.profile_edit {
        children.push(
            theme::caption_muted(
                l10n::format("Fans_ProfileEditing/Text", &[&names::fan_preset(edit.preset)]),
                theme,
            )
            .into(),
        );
        children.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::STAR])
                .column_spacing(16.0)
                .children((
                    Border::new().grid_column(0).content(profile_curve_editor(
                        FanChip::Cpu,
                        &edit.cpu,
                        l10n::get("Fans_ProfileCpu/Text"),
                        "profile-curve-cpu",
                        model,
                        theme,
                        cx,
                    )),
                    Border::new().grid_column(1).content(profile_curve_editor(
                        FanChip::Gpu,
                        &edit.gpu,
                        l10n::get("Fans_ProfileGpu/Text"),
                        "profile-curve-gpu",
                        model,
                        theme,
                        cx,
                    )),
                ))
                .into(),
        );
        children.push(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    Button::new()
                        .style(ButtonStyle::Accent)
                        .content(TextBlock::new().text(l10n::get("Fans_ProfileSave/Content")))
                        .on_click(cx.message(Msg::Fans(FansMsg::SaveProfile))),
                    Button::new()
                        .content(TextBlock::new().text(l10n::get("Fans_ProfileCancel/Content")))
                        .on_click(cx.message(Msg::Fans(FansMsg::CancelProfileEdit))),
                ))
                .into(),
        );
    } else {
        let description = match active {
            Some(preset) => curve_caption(&profiles, preset),
            None if fans.is_custom() => {
                names::fan_mode_description(FanControlMode::Custom, fans.fixed_speeds).to_owned()
            }
            None => fans.mode_description().to_owned(),
        };
        children.push(theme::caption_muted(description, theme).into());
        children.push(theme::caption_muted(l10n::get("Fans_ProfileConfig/Text"), theme).into());
        if active.is_some() {
            children.push(
                Button::new()
                    .content(TextBlock::new().text(l10n::get("Fans_ProfileEdit/Content")))
                    .on_click(cx.message(Msg::Fans(FansMsg::EditProfile)))
                    .into(),
            );
        }
    }
    theme::card(theme)
        .content(StackPanel::new().spacing(10.0).children(children))
        .into()
}

/// One chip's curve in the profile editor, with the live marker from the fan that follows it.
fn profile_curve_editor(
    chip: FanChip,
    curve: &FanCurve,
    title: &str,
    cache_key: &str,
    model: &Model,
    theme: Theme,
    cx: &mut ViewContext<MainWindow>,
) -> View {
    let (live_temperature, live_percent) = model
        .fans
        .manual_fans
        .iter()
        .find(|fan| fan.curve.chip == chip)
        .map(|fan| (fan.curve.live_temperature, fan.curve.live_percent))
        .unwrap_or((f64::NAN, f64::NAN));
    let input = CurveEditorInput {
        curve: curve.clone(),
        live_temperature,
        live_percent,
        fahrenheit: model.monitor.use_fahrenheit,
        palette: theme.palette(),
        on_change: cx.callback(move |curve| Msg::Fans(FansMsg::ProfileCurve(chip, curve))),
    };
    StackPanel::new()
        .spacing(8.0)
        .children((
            theme::caption(title),
            Border::new()
                .height(280.0)
                .content(component::<FanCurveEditor>(cache_key.to_owned(), input)),
        ))
        .into()
}

/// A profile's curves as they are in the file: each chip's floor and where it reaches its top boost.
fn curve_caption(profiles: &FanProfiles, preset: FanPreset) -> String {
    let cpu = curve_ends(&profiles.curve(preset, FanChip::Cpu));
    let gpu = curve_ends(&profiles.curve(preset, FanChip::Gpu));
    l10n::format(
        "FanPreset_Curve/Text",
        &[&cpu.0, &cpu.1, &cpu.2, &cpu.3, &gpu.0, &gpu.1, &gpu.2, &gpu.3],
    )
}

/// A curve's first and last points: (floor %, floor °C, top %, top °C).
fn curve_ends(curve: &FanCurve) -> (String, String, String, String) {
    let points = curve.points();
    let first = points.first().copied().unwrap_or(CurvePoint::new(20, 0));
    let last = points.last().copied().unwrap_or(CurvePoint::new(100, 100));
    (
        first.percent.to_string(),
        first.temperature.to_string(),
        last.percent.to_string(),
        last.temperature.to_string(),
    )
}

/// A fan: its name and what drives it, its rotor, its speed.
fn fan_tile(fan: &FanReading, model: &Model, theme: Theme, animate_boost: bool) -> View {
    let rotor = FanRotorInput {
        rpm: fan.rpm.unwrap_or(0),
        boost: fan.boost.map(f64::from),
        palette: theme.palette(),
        animate: model.animate(),
        animate_boost,
    };
    // The unit's text sits lower by the difference between the number and unit baselines (measured).
    let speed = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .horizontal_alignment(HorizontalAlignment::Center)
        .children((
            TextBlock::new()
                .text(format::rpm_number(fan.rpm))
                .font_size(32.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .font_family("Segoe UI Variable Display"),
            TextBlock::new()
                .text(format!(" {}", format::rpm_suffix()))
                .foreground(theme.text_secondary())
                .line_height(40.0)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(0.0, 14.0, 0.0, -14.0)),
        ));
    let body = StackPanel::new().spacing(12.0).children((
        StackPanel::new().children((
            theme::body_strong(&fan.name),
            theme::caption_muted(&fan.behavior_text, theme),
        )),
        Border::new()
            .height(200.0)
            .content(component::<FanRotor>(format!("fans-rotor-{}", fan.id.name()), rotor)),
        speed,
    ));
    theme::card(theme).content(body).into()
}

/// One fan in Custom: a fixed boost or a curve.
fn manual_card(
    index: usize,
    fan: &ManualFan,
    fahrenheit: bool,
    theme: Theme,
    cx: &mut ViewContext<MainWindow>,
) -> View {
    let kinds = [
        Segment::text(l10n::get("Fans_BoostFixed/Content")),
        Segment::text(l10n::get("Fans_BoostCurve/Content")),
    ];
    let kind = Segmented {
        segments: &kinds,
        selected: Some(usize::from(fan.use_curve)),
        enabled: true,
        stretch: false,
        theme,
    }
    .view(|i| cx.message(Msg::Fans(FansMsg::Kind(index, i == 1))));
    let mut header: Vec<View> = vec![
        theme::subtitle(&fan.name)
            .vertical_alignment(VerticalAlignment::Center)
            .into(),
    ];
    if fan.use_curve {
        let presets = DropDownButton::new()
            .content(TextBlock::new().text(l10n::get("Fans_Presets/Content")))
            .grid_column(1)
            .menu(Menu::new(
                [MenuItem::item("default", l10n::get("Fans_PresetDefault/Text"))],
                cx.callback(move |_: Key| Msg::Fans(FansMsg::DefaultCurve(index))),
            ));
        header.push(presets);
    }
    header.push(Border::new().grid_column(2).content(kind).into());
    let header = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
        .column_spacing(8.0)
        .children(header);

    let body: View = if fan.use_curve {
        let editor = CurveEditorInput {
            curve: fan.curve.curve.clone(),
            live_temperature: fan.curve.live_temperature,
            live_percent: fan.curve.live_percent,
            fahrenheit,
            palette: theme.palette(),
            on_change: cx.callback(move |curve| Msg::Fans(FansMsg::Curve(index, curve))),
        };
        StackPanel::new()
            .spacing(12.0)
            .children((
                Border::new()
                    .height(300.0)
                    .content(component::<FanCurveEditor>(format!("curve-{}", fan.id.name()), editor)),
                theme::caption_muted(l10n::get("Fans_CurveHelp/Text"), theme),
            ))
            .into()
    } else {
        let slider = Slider::new()
            .header(TextBlock::new().text(&fan.percent_header))
            .minimum(0.0)
            .maximum(100.0)
            .step_frequency(10.0)
            .value(fan.percent)
            .on_value_changed(crate::app::sync_callback(cx, move |value: f64| {
                Msg::Fans(FansMsg::Percent(index, value))
            }));
        let slider = slider_ticks::with_ticks(boost_keys(index, fan.percent, slider, cx), 10, theme);
        StackPanel::new()
            .spacing(12.0)
            .children((theme::big_number(fan.percent_text()), slider))
            .into()
    };
    theme::card(theme)
        .content(StackPanel::new().spacing(12.0).children((header, body)))
        .into()
}

/// The arrow keys move the fixed boost a whole step (WinUI's default SmallChange of 1 rounds back to the step it left);
/// Home and End go to the ends.
fn boost_keys(index: usize, percent: f64, slider: Slider, cx: &mut ViewContext<MainWindow>) -> View {
    let sender = cx.sender();
    let step = f64::from(opensense_contract::control::fan_speed::STEP);
    let keys = RoutedCallback::new(move |info: KeyEventInfo| {
        let right_to_left = l10n::is_right_to_left();
        let value = match info.key {
            VirtualKey::UP => percent + step,
            VirtualKey::DOWN => percent - step,
            VirtualKey::RIGHT => {
                if right_to_left {
                    percent - step
                } else {
                    percent + step
                }
            }
            VirtualKey::LEFT => {
                if right_to_left {
                    percent + step
                } else {
                    percent - step
                }
            }
            VirtualKey::HOME => 0.0,
            VirtualKey::END => 100.0,
            _ => return false,
        };
        // False only once the window has closed, when nothing is left to update.
        let _ = sender.send(Msg::Fans(FansMsg::Percent(index, value.clamp(0.0, 100.0))));
        true
    });
    Border::new().on_preview_key_down(keys).content(slider).into()
}

/// The cooling and performance cards (Performance alone, across the page, where nothing drives the fans).
fn controls(model: &Model, theme: Theme, cx: &mut ViewContext<MainWindow>) -> View {
    let fans = &model.fans;
    let mut cards: Vec<View> = Vec::new();
    if fans.cooling_available {
        cards.push(cooling_card(model, theme, cx));
    }
    let performance = performance_card(model, theme, cx);
    cards.push(if fans.cooling_available {
        Border::new().grid_column(1).content(performance).into()
    } else {
        Border::new().grid_column_span(2).content(performance).into()
    });
    Grid::new()
        .columns([GridLength::STAR, GridLength::STAR])
        .column_spacing(16.0)
        .children(cards)
        .into()
}

fn cooling_card(model: &Model, theme: Theme, cx: &mut ViewContext<MainWindow>) -> View {
    let fans = &model.fans;
    let segments: Vec<Segment> = FAN_MODES
        .iter()
        .map(|mode| Segment::text(names::fan_mode(*mode)))
        .collect();
    let modes = Segmented {
        segments: &segments,
        selected: Some(fans.mode_index()),
        enabled: fans.has_fans,
        stretch: true,
        theme,
    }
    .view(|i| cx.message(Msg::Fans(FansMsg::Mode(FAN_MODES[i]))));
    let mut children: Vec<View> = vec![
        theme::subtitle(l10n::get("Dashboard_Cooling/Text")).into(),
        modes,
        theme::caption_muted(fans.mode_description(), theme).into(),
    ];
    if let Some(reason) = &fans.lock_reason {
        children.push(
            InfoBar::new()
                .message(reason)
                .severity(InfoBarSeverity::Informational)
                .is_closable(false)
                .is_open(true)
                .into(),
        );
    }
    if fans.cool_boost_available {
        let text = StackPanel::new().children((
            theme::body_strong("CoolBoost"),
            theme::caption_muted(l10n::get("Dashboard_CoolBoost/Text"), theme),
        ));
        let switch = theme::bare_toggle(
            fans.cool_boost,
            crate::app::sync_callback(cx, |on: bool| Msg::Fans(FansMsg::CoolBoost(on))),
        );
        children.push(Grid::new().children((text, switch)).into());
    }
    theme::card(theme)
        .content(StackPanel::new().spacing(12.0).children(children))
        .into()
}

fn performance_card(model: &Model, theme: Theme, cx: &mut ViewContext<MainWindow>) -> View {
    let fans = &model.fans;
    let system = &model.system;
    let mut children: Vec<View> = vec![theme::subtitle(l10n::get("Dashboard_Performance/Text")).into()];
    if fans.operating_modes_available {
        let segments: Vec<Segment> = fans
            .operating_modes
            .iter()
            .map(|option| Segment::text(&option.name))
            .collect();
        let modes = Segmented {
            segments: &segments,
            selected: fans.operating_mode_index,
            enabled: true,
            stretch: true,
            theme,
        }
        .view(|i| cx.message(Msg::Fans(FansMsg::OperatingMode(i))));
        let mut section: Vec<View> = vec![
            modes,
            theme::caption_muted(fans.operating_mode_description(), theme).into(),
        ];
        if let Some(note) = &fans.operating_mode_note {
            section.push(theme::caption(note).foreground(theme.caution()).into());
        }
        children.push(StackPanel::new().spacing(12.0).children(section).into());
    }
    if system.power_plans_available {
        let names: Vec<String> = system.power_plans.iter().map(|plan| plan.name.clone()).collect();
        let combo = ComboBox::new()
            .header(TextBlock::new().text(l10n::get("Dashboard_PowerPlan/Header")))
            .items_source(names)
            .selected_index(system.selected_power_plan)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .on_selection_changed(crate::app::sync_callback(cx, |index: Option<usize>| {
                Msg::System(SystemMsg::PowerPlan(index))
            }));
        children.push(StackPanel::new().spacing(8.0).children((combo,)).into());
    }
    let cpu_segments: Vec<Segment> = CPU_MODES
        .iter()
        .map(|mode| Segment::text(names::cpu_mode(*mode)))
        .collect();
    let cpu_modes = Segmented {
        segments: &cpu_segments,
        selected: Some(model.cpu.mode().index()),
        enabled: true,
        stretch: true,
        theme,
    }
    .view(|i| cx.message(Msg::CpuMode(CPU_MODES[i])));
    children.push(
        StackPanel::new()
            .spacing(12.0)
            .children((
                theme::caption_muted(l10n::get("Dashboard_CpuMode/Text"), theme),
                cpu_modes,
                theme::caption_muted(names::cpu_mode_description(model.cpu.mode()), theme),
            ))
            .into(),
    );
    let power_source = l10n::get(if model.monitor.on_ac_power() {
        "PowerSource_PluggedIn"
    } else {
        "PowerSource_Battery"
    });
    let mut facts: Vec<View> = vec![
        StackPanel::new()
            .children((
                theme::caption_muted(l10n::get("Dashboard_PowerSource/Text"), theme),
                theme::body_strong(power_source),
            ))
            .into(),
    ];
    if model.monitor.has_system_temperature {
        facts.push(
            StackPanel::new()
                .grid_column(1)
                .children((
                    theme::caption_muted(l10n::get("Dashboard_SystemTemperature/Text"), theme),
                    theme::body_strong(model.monitor.system_temperature_text()),
                ))
                .into(),
        );
    }
    children.push(
        Grid::new()
            .columns([GridLength::Auto, GridLength::Auto])
            .column_spacing(24.0)
            .children(facts)
            .into(),
    );
    theme::card(theme)
        .content(StackPanel::new().spacing(12.0).children(children))
        .into()
}
