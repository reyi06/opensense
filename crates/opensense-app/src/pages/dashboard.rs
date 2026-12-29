//! The dashboard: the CPU and GPU temperature graphs, one above the other, the fan tiles below them. It scales to
//! the window (no scrolling): the two graphs share the height the header and the fan tiles leave.

use windows_reactor::*;

use crate::app::{Model, Msg};
use crate::controls::fan_rotor::{FanRotor, FanRotorInput};
use crate::controls::temperature_chart::{TemperatureChart, TemperatureChartInput};
use crate::controls::tile_grid;
use crate::format::{self, SharedHistory};
use crate::localization as l10n;
use crate::shell::window::MainWindow;
use crate::theme::{self, Theme};
use crate::viewmodels::monitor::FanReading;

const MIN_COLUMN_WIDTH: f64 = 240.0;

pub fn view(model: &Model, theme: Theme, animate_boost: bool, cx: &mut ViewContext<MainWindow>) -> Vec<View> {
    let monitor = &model.monitor;
    let header = Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
        theme::page_title(l10n::get("Dashboard_Title/Text")),
        Border::new()
            .grid_column(1)
            .vertical_alignment(VerticalAlignment::Center)
            .content(
                Button::new()
                    .content(TextBlock::new().text(l10n::get(if model.shell.fullscreen {
                        "Fullscreen_Exit/Content"
                    } else {
                        "Fullscreen_Enter/Content"
                    })))
                    .on_click(cx.message(Msg::ToggleFullscreen)),
            ),
    ));
    let mut top: Vec<View> = vec![header.into()];
    if model.fans.failsafe {
        top.push(
            InfoBar::new()
                .title(l10n::get("Dashboard_Failsafe/Title"))
                .message(l10n::get("Dashboard_Failsafe/Message"))
                .severity(InfoBarSeverity::Warning)
                .is_closable(false)
                .is_open(true)
                .into(),
        );
    }
    let top = StackPanel::new().spacing(16.0).children(top);

    let fans = fan_tiles(model, theme, animate_boost);
    let has_gpu = monitor.has_gpu;
    let mut grid = Grid::new()
        .width(model.page_width())
        .rows([GridLength::Auto, GridLength::STAR, GridLength::STAR, GridLength::Auto])
        .row_spacing(16.0);
    let mut items: Vec<View> = vec![top.into()];
    let cpu = temperature_card(
        "cpu-chart",
        l10n::get("Dashboard_CpuTemperature/Text"),
        monitor.cpu_temperature(),
        &monitor.cpu_history,
        &monitor.cpu_load_history,
        monitor.use_fahrenheit,
        theme,
    );
    items.push(if has_gpu {
        Border::new().grid_row(1).content(cpu).into()
    } else {
        Border::new().grid_row(1).grid_row_span(2).content(cpu).into()
    });
    if has_gpu {
        let gpu = temperature_card(
            "gpu-chart",
            l10n::get("Dashboard_GpuTemperature/Text"),
            monitor.gpu_temperature(),
            &monitor.gpu_history,
            &monitor.gpu_load_history,
            monitor.use_fahrenheit,
            theme,
        );
        items.push(Border::new().grid_row(2).content(gpu).into());
    }
    items.push(Border::new().grid_row(3).content(fans).into());
    grid = grid.children(items);
    vec![grid.into()]
}

/// The fan tiles: speed, what drives it, and the rotor.
fn fan_tiles(model: &Model, theme: Theme, animate_boost: bool) -> View {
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
    if tiles.is_empty() {
        return Border::new().into();
    }
    tile_grid::view(tiles, model.page_width(), MIN_COLUMN_WIDTH)
}

/// A temperature graph filling its card: a line at the current temperature with its value riding on it, and the
/// reading under the pointer on hover.
fn temperature_card(
    key: &'static str,
    caption: &str,
    current: Option<f64>,
    history: &SharedHistory,
    load: &SharedHistory,
    fahrenheit: bool,
    theme: Theme,
) -> View {
    let input = TemperatureChartInput {
        caption: caption.to_owned(),
        series: history.snapshot(),
        load: Some(load.snapshot()),
        current,
        fahrenheit,
        palette: theme.palette(),
    };
    theme::card(theme)
        .padding(Thickness::uniform(16.0))
        .content(component::<TemperatureChart>(key, input))
        .into()
}

/// A fan: its speed and what drives it, and a rotor that shrinks to fit when the tile is narrow.
fn fan_tile(fan: &FanReading, model: &Model, theme: Theme, animate_boost: bool) -> View {
    // Both lines are 40 px high with the text at their top, and the unit's baseline sits 14 px above the number's
    // (measured): move it down so number and unit share a baseline.
    let speed = StackPanel::new().orientation(Orientation::Horizontal).children((
        theme::tile_value(format::rpm_number(fan.rpm)),
        TextBlock::new()
            .text(format!(" {}", format::rpm_suffix()))
            .foreground(theme.text_secondary())
            .line_height(40.0)
            .vertical_alignment(VerticalAlignment::Top)
            .margin(Thickness::new(0.0, 14.0, 0.0, -14.0)),
    ));
    let text = StackPanel::new()
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            speed,
            theme::caption_muted(&fan.behavior_text, theme)
                .text_wrapping(TextWrapping::NoWrap)
                .text_trimming(TextTrimming::CharacterEllipsis),
        ));
    let rotor = FanRotorInput {
        rpm: fan.rpm.unwrap_or(0),
        boost: fan.boost.map(f64::from),
        palette: theme.palette(),
        animate: model.animate(),
        animate_boost,
    };
    let row = Grid::new()
        .grid_row(1)
        .columns([GridLength::Auto, GridLength::STAR])
        .column_spacing(12.0)
        .children((
            text,
            Border::new()
                .grid_column(1)
                .height(150.0)
                .vertical_alignment(VerticalAlignment::Center)
                .content(component::<FanRotor>(format!("rotor-{}", fan.id.name()), rotor)),
        ));
    let body = Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .row_spacing(4.0)
        .children((theme::caption_muted(&fan.name, theme), row));
    theme::card(theme)
        .padding(Thickness::uniform(16.0))
        .content(body)
        .into()
}
