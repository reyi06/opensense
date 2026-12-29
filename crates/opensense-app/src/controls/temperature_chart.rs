//! The dashboard's temperature graph: the recent readings (history and load) full width, a horizontal line at the
//! current temperature with its value riding on the line, and a readout at the pointer on hover. The pointer moves
//! redraw its own surface without going through the app.

use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_SEMI_BOLD;
use windows_reactor::{
    Border, Callback, Component, ComponentContext, ElementObservation, ElementRef, Grid, PointerCallback,
    PointerEventInfo, RoutedCallback, View, ViewContext,
};

use crate::controls::canvas::{Drawing, HostedSurface, Painter, Palette, TextStyle};
use crate::controls::history_chart::{HistoryChart, temperature_y};
use crate::format::{self, HistorySeries, temperature_scale};
use crate::localization as l10n;

const CAPTION_FONT: &str = "Segoe UI Variable Text";
const CAPTION_SIZE: f32 = 12.0;
const VALUE_SIZE: f32 = 13.0;
const HOVER_SIZE: f32 = 12.0;

#[derive(Clone, PartialEq)]
pub struct TemperatureChartInput {
    /// "CPU temperature" / "GPU temperature", drawn small in the graph's corner.
    pub caption: String,
    /// Recent temperatures (°C), newest on the right.
    pub series: HistorySeries,
    /// Recent load (%) drawn as the thin secondary line.
    pub load: Option<HistorySeries>,
    /// The latest temperature (°C): its line and label; `None` hides them.
    pub current: Option<f64>,
    pub fahrenheit: bool,
    pub palette: Palette,
}

pub enum TemperatureChartMessage {}

pub struct TemperatureChart {
    state: Rc<RefCell<State>>,
    host: ElementRef<Grid>,
    _host: ElementObservation,
    moved: PointerCallback,
    exited: Callback<PointerEventInfo>,
}

struct State {
    caption: String,
    series: HistorySeries,
    load: Option<HistorySeries>,
    current: Option<f64>,
    fahrenheit: bool,
    palette: Palette,
    /// The pointer over the graph (DIPs, left to right), `None` when away.
    hover: Option<(f64, f64)>,
    surface: HostedSurface,
}

impl State {
    fn redraw(&mut self) {
        let picture = Picture {
            caption: &self.caption,
            series: &self.series,
            load: self.load.as_ref(),
            current: self.current,
            fahrenheit: self.fahrenheit,
            palette: &self.palette,
            hover: self.hover,
        };
        self.surface
            .draw(&mut |painter, width, height| picture.draw(painter, width, height));
    }
}

impl Component for TemperatureChart {
    type Input = TemperatureChartInput;
    type Message = TemperatureChartMessage;

    fn create(input: &TemperatureChartInput, _: &ComponentContext<Self>) -> Self {
        let state = Rc::new(RefCell::new(State {
            caption: input.caption.clone(),
            series: input.series.clone(),
            load: input.load.clone(),
            current: input.current,
            fahrenheit: input.fahrenheit,
            palette: input.palette,
            hover: None,
            surface: HostedSurface::default(),
        }));
        let host = ElementRef::<Grid>::new();
        let weak = Rc::downgrade(&state);
        let reference = host.clone();
        let observation = host.observe_composition_host(move |event| {
            let Some(state) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if state.surface.on_event(event, &reference) {
                state.redraw();
            }
        });
        let moved = {
            let weak = Rc::downgrade(&state);
            PointerCallback::Routed(RoutedCallback::new(move |info: PointerEventInfo| {
                let Some(state) = weak.upgrade() else { return false };
                let mut state = state.borrow_mut();
                let x = if l10n::is_right_to_left() {
                    state.surface.size.0 - info.x
                } else {
                    info.x
                };
                let hover = Some((x, info.y));
                if state.hover != hover {
                    state.hover = hover;
                    state.redraw();
                }
                false
            }))
        };
        let exited = {
            let weak = Rc::downgrade(&state);
            Callback::new(move |_: PointerEventInfo| {
                let Some(state) = weak.upgrade() else { return };
                let mut state = state.borrow_mut();
                if state.hover.take().is_some() {
                    state.redraw();
                }
            })
        };
        Self {
            state,
            host,
            _host: observation,
            moved,
            exited,
        }
    }

    fn input_changed(&mut self, input: &TemperatureChartInput, _: &ComponentContext<Self>) {
        let mut state = self.state.borrow_mut();
        let changed = state.caption != input.caption
            || state.series != input.series
            || state.load != input.load
            || state.current.map(f64::to_bits) != input.current.map(f64::to_bits)
            || state.fahrenheit != input.fahrenheit
            || state.palette != input.palette;
        if !changed {
            return;
        }
        state.caption = input.caption.clone();
        state.series = input.series.clone();
        state.load = input.load.clone();
        state.current = input.current;
        state.fahrenheit = input.fahrenheit;
        state.palette = input.palette;
        state.redraw();
    }

    fn update(&mut self, _: TemperatureChartMessage, _: &ComponentContext<Self>) {}

    fn view(&self, _: &TemperatureChartInput, _: &mut ViewContext<Self>) -> View {
        Border::new()
            .background(windows_reactor::Color::argb(0, 0, 0, 0))
            .on_pointer_moved(self.moved.clone())
            .on_pointer_exited(self.exited.clone())
            .content(Grid::new().element_ref(&self.host))
            .into()
    }
}

struct Picture<'a> {
    caption: &'a str,
    series: &'a HistorySeries,
    load: Option<&'a HistorySeries>,
    current: Option<f64>,
    fahrenheit: bool,
    palette: &'a Palette,
    hover: Option<(f64, f64)>,
}

impl Picture<'_> {
    fn draw(&self, painter: &mut Painter, w: f32, h: f32) {
        let palette = self.palette;
        HistoryChart {
            series: self.series.clone(),
            secondary: self.load.cloned(),
        }
        .draw(painter, w, h, palette);

        let caption_style = TextStyle {
            family: CAPTION_FONT,
            size: CAPTION_SIZE,
            ..TextStyle::default()
        };
        let value_style = TextStyle {
            family: CAPTION_FONT,
            size: VALUE_SIZE,
            weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
            ..TextStyle::default()
        };
        let hover_style = TextStyle {
            family: CAPTION_FONT,
            size: HOVER_SIZE,
            weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
            ..TextStyle::default()
        };
        painter.text(self.caption, 8.0, 6.0, &caption_style, palette.text_secondary());

        // The line at the current temperature, its label riding on it.
        if let Some(current) = self.current {
            let y = temperature_y(current, h);
            let color = temperature_scale::color_for(current);
            painter.line(0.0, y, w, y, color.with_alpha(0xE0), 1.4);
            let label = format::temperature(Some(current), self.fahrenheit);
            let (text_w, text_h) = painter.measure(&label, &value_style);
            let pad_x = 7.0;
            let pad_y = 2.0;
            let pill_w = text_w + pad_x * 2.0;
            let pill_h = text_h + pad_y * 2.0;
            let left = w - pill_w - 6.0;
            let top = (y - pill_h / 2.0).clamp(4.0, (h - pill_h - 4.0).max(4.0));
            painter.fill_rounded_rect(left, top, pill_w, pill_h, pill_h / 2.0, palette.surface());
            painter.stroke_rounded_rect(left, top, pill_w, pill_h, pill_h / 2.0, color.with_alpha(0xE0), 1.2);
            painter.text(&label, left + pad_x, top + pad_y, &value_style, palette.text_primary());
        }

        // Hover: a vertical guide on the nearest reading, its point, and the reading (and load) at it.
        let Some((hover_x, _)) = self.hover else { return };
        let buffer = self.series.borrow();
        let capacity = buffer.capacity();
        let len = buffer.len();
        if len == 0 || capacity < 2 {
            return;
        }
        let step = w / (capacity - 1) as f32;
        let offset = (capacity - len) as f32 * step;
        let x = hover_x as f32;
        if x < offset - step * 0.5 || x > w {
            return;
        }
        let index = (((x - offset) / step).round() as isize).clamp(0, len as isize - 1) as usize;
        let Some(value) = buffer.get(index) else { return };
        let point_x = offset + index as f32 * step;
        let point_y = temperature_y(value, h);
        painter.line(point_x, 0.0, point_x, h, palette.text_tertiary().with_alpha(0x80), 1.0);
        painter.fill_circle(point_x, point_y, 3.8, palette.text_primary());
        painter.stroke_circle(point_x, point_y, 3.8, palette.surface(), 1.4);

        let temperature = format::temperature(Some(value), self.fahrenheit);
        let mut text = temperature.clone();
        if let Some(load) = self.load
            && let Some(percent) = load.borrow().get(index)
        {
            text = l10n::format(
                "Dashboard_ChartHover/Text",
                &[&temperature, &format::percent(Some(percent))],
            );
        }
        let (text_w, text_h) = painter.measure(&text, &hover_style);
        let pad_x = 8.0;
        let pad_y = 4.0;
        let pill_w = text_w + pad_x * 2.0;
        let pill_h = text_h + pad_y * 2.0;
        let left = (point_x + 10.0).min(w - pill_w - 4.0).max(4.0);
        let top = (point_y - pill_h - 8.0).clamp(4.0, (h - pill_h - 4.0).max(4.0));
        painter.fill_rounded_rect(left, top, pill_w, pill_h, 6.0, palette.surface());
        painter.stroke_rounded_rect(
            left,
            top,
            pill_w,
            pill_h,
            6.0,
            palette.text_tertiary().with_alpha(0x66),
            1.0,
        );
        painter.text(&text, left + pad_x, top + pad_y, &hover_style, palette.text_primary());
    }
}
