//! Floating keyboard overlay: 87-key TKL and 104-key full layouts drawn with
//! egui's painter. Key identities are Win32 Set 1 scan codes (extended keys
//! carry an E0 flag, Pause is normalised to E1 45).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, Vec2,
};

use crate::theme;
use crate::tools_input::MonitorSnapshot;

pub const BASE_UNIT: f32 = 38.0;
pub const PADDING: f32 = 9.0;

#[derive(Clone, Copy, Debug)]
pub struct KeyDef {
    pub id: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub en: &'static str,
    pub ru: &'static str,
    /// 1.0 for a normal key; smaller for wide keys with long legends.
    pub text_scale: f32,
}

impl KeyDef {
    fn new(id: u16, x: f32, y: f32, w: f32, en: &'static str, ru: &'static str) -> Self {
        let longest = en.chars().count().max(ru.chars().count());
        let text_scale = match longest {
            0..=2 => 1.0,
            3..=4 => 0.78,
            5..=6 => 0.62,
            _ => 0.52,
        };
        Self {
            id,
            x,
            y,
            w,
            h: 1.0,
            en,
            ru,
            text_scale,
        }
    }

    fn tall(id: u16, x: f32, y: f32, w: f32, h: f32, en: &'static str, ru: &'static str) -> Self {
        Self {
            h,
            ..Self::new(id, x, y, w, en, ru)
        }
    }
}

pub fn layout_units(layout: &str) -> (f32, f32) {
    if layout == "full" {
        (22.5, 6.5)
    } else {
        (18.25, 6.5)
    }
}

pub fn overlay_size(layout: &str, selected: &[u16], scale: f32) -> Vec2 {
    overlay_size_for(&display_keys(layout, selected), scale)
}

pub fn overlay_size_for(display: &DisplayKeys, scale: f32) -> Vec2 {
    let (w, h) = display.units();
    let unit = BASE_UNIT * scale;
    Vec2::new(
        w * unit + PADDING * 2.0 * scale,
        h * unit + PADDING * 2.0 * scale,
    )
}

/// Keys shown on the floating overlay.
#[derive(Clone, Debug)]
pub struct DisplayKeys {
    keys: Cow<'static, [KeyDef]>,
    width: f32,
    height: f32,
}

impl DisplayKeys {
    pub fn keys(&self) -> &[KeyDef] {
        &self.keys
    }

    /// Width and height in key units.
    pub fn units(&self) -> (f32, f32) {
        (self.width, self.height)
    }
}

pub fn is_known_key(id: u16) -> bool {
    keys("full").iter().any(|key| key.id == id)
}

/// Resolves the keys to paint. An empty selection keeps the whole layout;
/// otherwise only the chosen keys are packed into centered rows, keeping
/// their physical row order and relative widths (WASD forms its usual T).
pub fn display_keys(layout: &str, selected: &[u16]) -> DisplayKeys {
    if selected.is_empty() {
        let (width, height) = layout_units(layout);
        return DisplayKeys {
            keys: Cow::Borrowed(keys(layout)),
            width,
            height,
        };
    }
    let mut rows: BTreeMap<i32, Vec<&'static KeyDef>> = BTreeMap::new();
    for key in keys("full") {
        if selected.contains(&key.id) {
            rows.entry((key.y * 100.0).round() as i32)
                .or_default()
                .push(key);
        }
    }
    if rows.is_empty() {
        let (width, height) = layout_units(layout);
        return DisplayKeys {
            keys: Cow::Borrowed(keys(layout)),
            width,
            height,
        };
    }
    let mut prepared: Vec<(Vec<&'static KeyDef>, f32)> = Vec::with_capacity(rows.len());
    let mut max_width = 0.0f32;
    for (_, mut row) in rows {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        let row_width: f32 = row.iter().map(|key| key.w).sum();
        max_width = max_width.max(row_width);
        prepared.push((row, row_width));
    }
    let height = prepared.len() as f32;
    let mut placed = Vec::with_capacity(selected.len());
    for (row_index, (row, row_width)) in prepared.into_iter().enumerate() {
        let mut x = (max_width - row_width) * 0.5;
        for key in row {
            let mut copy = *key;
            copy.x = x;
            copy.y = row_index as f32;
            copy.h = 1.0;
            x += key.w;
            placed.push(copy);
        }
    }
    DisplayKeys {
        keys: Cow::Owned(placed),
        width: max_width,
        height,
    }
}

/// Size of the clickable key picker for the given available width.
pub fn picker_size(layout: &str, width: f32) -> Vec2 {
    let (units_w, units_h) = layout_units(layout);
    let unit = width / units_w;
    Vec2::new(width, units_h * unit)
}

/// Hit rectangles for every key of `layout` inside `rect` (as from picker_size).
pub fn picker_rects(rect: Rect, layout: &str) -> Vec<(u16, Rect)> {
    let (units_w, _) = layout_units(layout);
    let unit = rect.width() / units_w;
    let gap = (unit * 0.085).clamp(1.2, 4.2);
    let mut out = Vec::with_capacity(keys(layout).len());
    for key in keys(layout) {
        let min = Pos2::new(rect.left() + key.x * unit, rect.top() + key.y * unit);
        let max = Pos2::new(
            rect.left() + (key.x + key.w) * unit,
            rect.top() + (key.y + key.h) * unit,
        );
        out.push((key.id, Rect::from_min_max(min, max).shrink(gap)));
    }
    out
}

/// Paints the key picker keyboard. Empty `selected` means the full keyboard is
/// currently shown; chosen keys are highlighted, the rest stay selectable.
pub fn paint_picker(
    painter: &Painter,
    rect: Rect,
    layout: &str,
    selected: &[u16],
    hovered: Option<u16>,
) {
    let (units_w, _) = layout_units(layout);
    let unit = rect.width() / units_w;
    let radius = CornerRadius::same((4.5 * unit / BASE_UNIT).clamp(2.0, 9.0).round() as u8);
    let filtering = !selected.is_empty();
    for (key, (_, key_rect)) in keys(layout).iter().zip(picker_rects(rect, layout)) {
        let chosen = filtering && selected.contains(&key.id);
        let is_hovered = hovered == Some(key.id);
        let (fill, stroke, text_color) = if chosen {
            (
                theme::mix(theme::CARD2, theme::accent(), 0.34),
                Stroke::new(2.0, theme::accent()),
                theme::TEXT,
            )
        } else if is_hovered {
            (
                theme::mix(theme::CARD2, theme::accent(), 0.12),
                Stroke::new(1.4, theme::with_alpha(theme::accent(), 210)),
                if filtering { theme::MUTED } else { theme::TEXT },
            )
        } else {
            (
                theme::CARD2,
                Stroke::new(
                    1.0,
                    theme::with_alpha(theme::BORDER, if filtering { 120 } else { 170 }),
                ),
                if filtering { theme::MUTED } else { theme::TEXT },
            )
        };
        painter.rect_filled(key_rect, radius, fill);
        painter.rect_stroke(key_rect, radius, stroke, egui::StrokeKind::Inside);
        paint_key_legend(painter, key, key_rect, unit, text_color);
    }
}

fn push(
    keys: &mut Vec<KeyDef>,
    id: u16,
    x: f32,
    y: f32,
    w: f32,
    en: &'static str,
    ru: &'static str,
) {
    keys.push(KeyDef::new(id, x, y, w, en, ru));
}

fn push_tall(
    keys: &mut Vec<KeyDef>,
    id: u16,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    en: &'static str,
    ru: &'static str,
) {
    keys.push(KeyDef::tall(id, x, y, w, h, en, ru));
}

fn build_keys(full: bool) -> Vec<KeyDef> {
    let mut keys = Vec::with_capacity(if full { 104 } else { 87 });
    let e0 = 0x0100u16;

    // Row 0: Esc + function keys + nav top row.
    push(&mut keys, 0x01, 0.0, 0.0, 1.0, "Esc", "Esc");
    let f_ids: [u16; 12] = [
        0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    ];
    let f_x: [f32; 12] = [
        2.0, 3.0, 4.0, 5.0, 6.5, 7.5, 8.5, 9.5, 11.0, 12.0, 13.0, 14.0,
    ];
    let f_names: [&'static str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    for i in 0..12 {
        push(
            &mut keys, f_ids[i], f_x[i], 0.0, 1.0, f_names[i], f_names[i],
        );
    }
    push(&mut keys, e0 | 0x37, 15.25, 0.0, 1.0, "PrtSc", "PrtSc");
    push(&mut keys, 0x46, 16.25, 0.0, 1.0, "ScrLk", "ScrLk");
    push(&mut keys, 0x0245, 17.25, 0.0, 1.0, "Pause", "Pause");

    // Row 1: number row + Backspace + Ins/Home/PgUp.
    let num_ids: [u16; 12] = [
        0x29, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C,
    ];
    let num_en: [&'static str; 12] = ["`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-"];
    let num_ru: [&'static str; 12] = ["Ё", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-"];
    for i in 0..12 {
        push(
            &mut keys, num_ids[i], i as f32, 1.5, 1.0, num_en[i], num_ru[i],
        );
    }
    push(&mut keys, 0x0D, 12.0, 1.5, 1.0, "=", "=");
    push(&mut keys, 0x0E, 13.0, 1.5, 2.0, "Backspace", "Backsp");
    push(&mut keys, e0 | 0x52, 15.25, 1.5, 1.0, "Ins", "Вст");
    push(&mut keys, e0 | 0x47, 16.25, 1.5, 1.0, "Home", "Нач");
    push(&mut keys, e0 | 0x49, 17.25, 1.5, 1.0, "PgUp", "СтрВх");

    // Row 2: Tab + QWERTY + Del/End/PgDn.
    push(&mut keys, 0x0F, 0.0, 2.5, 1.5, "Tab", "Tab");
    let q_ids: [u16; 12] = [
        0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B,
    ];
    let q_en: [&'static str; 12] = ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]"];
    let q_ru: [&'static str; 12] = ["Й", "Ц", "У", "К", "Е", "Н", "Г", "Ш", "Щ", "З", "Х", "Ъ"];
    for i in 0..12 {
        push(
            &mut keys,
            q_ids[i],
            1.5 + i as f32,
            2.5,
            1.0,
            q_en[i],
            q_ru[i],
        );
    }
    push(&mut keys, 0x2B, 13.5, 2.5, 1.5, "\\", "\\");
    push(&mut keys, e0 | 0x53, 15.25, 2.5, 1.0, "Del", "Удл");
    push(&mut keys, e0 | 0x4F, 16.25, 2.5, 1.0, "End", "Кон");
    push(&mut keys, e0 | 0x51, 17.25, 2.5, 1.0, "PgDn", "СтрВн");

    // Row 3: Caps + ASDF + Enter.
    push(&mut keys, 0x3A, 0.0, 3.5, 1.75, "Caps", "Caps");
    let a_ids: [u16; 11] = [
        0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28,
    ];
    let a_en: [&'static str; 11] = ["A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'"];
    let a_ru: [&'static str; 11] = ["Ф", "Ы", "В", "А", "П", "Р", "О", "Л", "Д", "Ж", "Э"];
    for i in 0..11 {
        push(
            &mut keys,
            a_ids[i],
            1.75 + i as f32,
            3.5,
            1.0,
            a_en[i],
            a_ru[i],
        );
    }
    push(&mut keys, 0x1C, 12.75, 3.5, 2.25, "Enter", "Ввод");

    // Row 4: Shift + ZXCV + Up arrow.
    push(&mut keys, 0x2A, 0.0, 4.5, 2.25, "Shift", "Shift");
    let z_ids: [u16; 10] = [0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35];
    let z_en: [&'static str; 10] = ["Z", "X", "C", "V", "B", "N", "M", ",", ".", "/"];
    let z_ru: [&'static str; 10] = ["Я", "Ч", "С", "М", "И", "Т", "Ь", "Б", "Ю", "."];
    for i in 0..10 {
        push(
            &mut keys,
            z_ids[i],
            2.25 + i as f32,
            4.5,
            1.0,
            z_en[i],
            z_ru[i],
        );
    }
    push(&mut keys, 0x36, 12.25, 4.5, 2.75, "Shift", "Shift");
    push(&mut keys, e0 | 0x48, 16.25, 4.5, 1.0, "↑", "↑");

    // Row 5: bottom modifiers + Space + arrow cluster.
    push(&mut keys, 0x1D, 0.0, 5.5, 1.25, "Ctrl", "Ctrl");
    push(&mut keys, e0 | 0x5B, 1.25, 5.5, 1.25, "Win", "Win");
    push(&mut keys, 0x38, 2.5, 5.5, 1.25, "Alt", "Alt");
    push(&mut keys, 0x39, 3.75, 5.5, 6.25, "", "");
    push(&mut keys, e0 | 0x38, 10.0, 5.5, 1.25, "Alt", "Alt");
    push(&mut keys, e0 | 0x5C, 11.25, 5.5, 1.25, "Win", "Win");
    push(&mut keys, e0 | 0x5D, 12.5, 5.5, 1.25, "Menu", "Меню");
    push(&mut keys, e0 | 0x1D, 13.75, 5.5, 1.25, "Ctrl", "Ctrl");
    push(&mut keys, e0 | 0x4B, 15.25, 5.5, 1.0, "←", "←");
    push(&mut keys, e0 | 0x50, 16.25, 5.5, 1.0, "↓", "↓");
    push(&mut keys, e0 | 0x4D, 17.25, 5.5, 1.0, "→", "→");

    if full {
        let nx = 18.5f32;
        push(&mut keys, 0x45, nx, 0.0, 1.0, "Num", "Num");
        push(&mut keys, e0 | 0x35, nx + 1.0, 0.0, 1.0, "/", "/");
        push(&mut keys, 0x37, nx + 2.0, 0.0, 1.0, "*", "*");
        push(&mut keys, 0x4A, nx + 3.0, 0.0, 1.0, "-", "-");
        push(&mut keys, 0x47, nx, 1.5, 1.0, "7", "7");
        push(&mut keys, 0x48, nx + 1.0, 1.5, 1.0, "8", "8");
        push(&mut keys, 0x49, nx + 2.0, 1.5, 1.0, "9", "9");
        push_tall(&mut keys, 0x4E, nx + 3.0, 1.5, 1.0, 2.0, "+", "+");
        push(&mut keys, 0x4B, nx, 2.5, 1.0, "4", "4");
        push(&mut keys, 0x4C, nx + 1.0, 2.5, 1.0, "5", "5");
        push(&mut keys, 0x4D, nx + 2.0, 2.5, 1.0, "6", "6");
        push(&mut keys, 0x4F, nx, 3.5, 1.0, "1", "1");
        push(&mut keys, 0x50, nx + 1.0, 3.5, 1.0, "2", "2");
        push(&mut keys, 0x51, nx + 2.0, 3.5, 1.0, "3", "3");
        push_tall(
            &mut keys,
            e0 | 0x1C,
            nx + 3.0,
            3.5,
            1.0,
            2.0,
            "Enter",
            "Ввод",
        );
        push(&mut keys, 0x52, nx, 4.5, 2.0, "0", "0");
        push(&mut keys, 0x53, nx + 2.0, 4.5, 1.0, ".", ".");
    }

    keys
}

pub fn keys(layout: &str) -> &'static [KeyDef] {
    static TKL: OnceLock<Vec<KeyDef>> = OnceLock::new();
    static FULL: OnceLock<Vec<KeyDef>> = OnceLock::new();
    if layout == "full" {
        FULL.get_or_init(|| build_keys(true))
    } else {
        TKL.get_or_init(|| build_keys(false))
    }
}

fn contrast_text(fill: Color32) -> Color32 {
    let luma = 0.2126 * fill.r() as f32 + 0.7152 * fill.g() as f32 + 0.0722 * fill.b() as f32;
    if luma > 140.0 {
        Color32::from_rgb(0x0b, 0x10, 0x16)
    } else {
        theme::TEXT
    }
}

/// Paints the keys inside `rect` (the panel bounds, in points).
#[allow(clippy::too_many_arguments)]
pub fn paint(
    painter: &Painter,
    rect: Rect,
    display: &DisplayKeys,
    scale: f32,
    snapshot: &MonitorSnapshot,
    now: Instant,
    show_ms: bool,
    opacity: f32,
) {
    let accent = theme::accent();
    let opacity = opacity.clamp(0.0, 1.0);
    let panel_radius = CornerRadius::same((12.0 * scale).round().clamp(4.0, 40.0) as u8);
    let panel_alpha = (232.0 * opacity).round() as u8;
    if panel_alpha > 0 {
        painter.rect_filled(
            rect,
            panel_radius,
            Color32::from_rgba_unmultiplied(0x0c, 0x11, 0x17, panel_alpha),
        );
        let border_alpha = (190.0 * opacity).round() as u8;
        if border_alpha > 0 {
            painter.rect_stroke(
                rect,
                panel_radius,
                Stroke::new(1.0, theme::with_alpha(theme::BORDER, border_alpha)),
                egui::StrokeKind::Inside,
            );
        }
    }

    let unit = BASE_UNIT * scale;
    let pad = PADDING * scale;
    let origin = Pos2::new(rect.left() + pad, rect.top() + pad);
    let gap = (unit * 0.085).clamp(1.2, 4.2);
    let radius = CornerRadius::same((4.5 * scale).clamp(2.0, 9.0) as u8);

    for key in display.keys() {
        let min = Pos2::new(origin.x + key.x * unit, origin.y + key.y * unit);
        let max = Pos2::new(
            origin.x + (key.x + key.w) * unit,
            origin.y + (key.y + key.h) * unit,
        );
        let key_rect = Rect::from_min_max(min, max).shrink(gap);
        let pressed = snapshot.keys_down.contains_key(&key.id);
        let held_ms = show_ms.then(|| snapshot.held_ms(key.id, now)).flatten();
        let recent_ms = show_ms.then(|| snapshot.recent_ms(key.id, now)).flatten();
        let recent = recent_ms.is_some();

        let (fill, stroke, text_color) = if pressed {
            let glow = theme::mix(accent, Color32::WHITE, 0.25);
            (glow, Stroke::new(1.4 * scale, accent), contrast_text(glow))
        } else if recent {
            (
                theme::mix(theme::CARD2, accent, 0.22),
                Stroke::new(1.0, theme::with_alpha(accent, 140)),
                theme::TEXT,
            )
        } else {
            (
                theme::CARD2,
                Stroke::new(1.0, theme::with_alpha(theme::BORDER, 170)),
                theme::TEXT,
            )
        };
        painter.rect_filled(key_rect, radius, fill);
        painter.rect_stroke(key_rect, radius, stroke, egui::StrokeKind::Inside);

        let center = key_rect.center();
        let ms_value = held_ms.or(recent_ms);
        let show_legend = !key.en.is_empty() && ms_value.is_none();
        if show_legend {
            paint_key_legend(painter, key, key_rect, unit, text_color);
        }
        if let Some(ms) = ms_value {
            let text = format!("{ms}");
            let value_size =
                (unit * 0.36)
                    .clamp(8.0, 22.0)
                    .min(fit_size(&text, key_rect.width() - 3.0, 0.58));
            let value_color = if pressed {
                text_color
            } else {
                theme::mix(theme::TEXT, accent, 0.55)
            };
            let top = key_rect.top() + key_rect.height() * 0.42;
            painter.text(
                Pos2::new(center.x, top),
                Align2::CENTER_CENTER,
                &text,
                FontId::proportional(value_size),
                value_color,
            );
            painter.text(
                Pos2::new(center.x, key_rect.top() + key_rect.height() * 0.76),
                Align2::CENTER_CENTER,
                "ms",
                FontId::proportional((unit * 0.19).clamp(6.0, 11.0)),
                if pressed {
                    theme::with_alpha(text_color, 210)
                } else {
                    theme::MUTED
                },
            );
        }
    }
}

fn paint_key_legend(
    painter: &Painter,
    key: &KeyDef,
    key_rect: Rect,
    unit: f32,
    text_color: Color32,
) {
    let center = key_rect.center();
    let ru_same = key.ru == key.en || key.ru.is_empty();
    let has_primary = key.en.chars().count() <= 3 && key.en.chars().all(|c| c.is_ascii());
    let both_scripts =
        !ru_same && key.en.chars().all(|c| c.is_ascii()) && key.ru.chars().any(|c| !c.is_ascii());
    let base_size = (unit * 0.34 * key.text_scale).clamp(7.0, 21.0);
    if both_scripts && has_primary {
        let en_size = base_size.min(fit_size(key.en, key_rect.width() - 4.0, 0.62));
        let ru_size = (en_size * 0.80).min(fit_size(key.ru, key_rect.width() - 4.0, 0.62));
        painter.text(
            Pos2::new(center.x, key_rect.top() + key_rect.height() * 0.32),
            Align2::CENTER_CENTER,
            key.en,
            FontId::proportional(en_size),
            text_color,
        );
        painter.text(
            Pos2::new(center.x, key_rect.top() + key_rect.height() * 0.70),
            Align2::CENTER_CENTER,
            key.ru,
            FontId::proportional(ru_size),
            theme::with_alpha(text_color, 190),
        );
    } else {
        let legend = key.en;
        let size = base_size.min(fit_size(legend, key_rect.width() - 4.0, 0.62));
        painter.text(
            center,
            Align2::CENTER_CENTER,
            legend,
            FontId::proportional(size),
            text_color,
        );
    }
}

fn fit_size(text: &str, max_width: f32, char_width_factor: f32) -> f32 {
    let chars = text.chars().count().max(1) as f32;
    (max_width / (chars * char_width_factor)).max(5.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn layouts_have_expected_key_counts_and_unique_ids() {
        let tkl = keys("tkl");
        let full = keys("full");
        assert_eq!(tkl.len(), 87);
        assert_eq!(full.len(), 104);
        for list in [tkl, full] {
            let mut ids = HashSet::new();
            for key in list {
                assert!(ids.insert(key.id), "duplicate scan code {:04x}", key.id);
                assert!(key.w > 0.0 && key.h > 0.0);
                assert!(key.x >= 0.0 && key.y >= 0.0);
                assert!(
                    key.x + key.w <= layout_units("full").0 + 0.001,
                    "key {} outside width",
                    key.en
                );
                assert!(
                    key.y + key.h <= layout_units("full").1 + 0.001,
                    "key {} outside height",
                    key.en
                );
            }
        }
        let full_ids: HashSet<u16> = full.iter().map(|k| k.id).collect();
        for key in tkl {
            assert!(
                full_ids.contains(&key.id),
                "full layout misses {:?}",
                key.en
            );
        }
    }

    #[test]
    fn tkl_stays_inside_its_own_width() {
        let (w, h) = layout_units("tkl");
        assert_eq!((w, h), (18.25, 6.5));
        for key in keys("tkl") {
            assert!(key.x + key.w <= w + 0.001, "{} overflows", key.en);
        }
        let (fw, fh) = layout_units("full");
        assert_eq!((fw, fh), (22.5, 6.5));
    }

    #[test]
    fn landmarks_have_expected_scan_codes_and_russian_legends() {
        let tkl = keys("tkl");
        let find = |id: u16| tkl.iter().find(|k| k.id == id).expect("key exists");
        assert_eq!(find(0x1E).en, "A");
        assert_eq!(find(0x1E).ru, "Ф");
        assert_eq!(find(0x10).en, "Q");
        assert_eq!(find(0x10).ru, "Й");
        assert_eq!(find(0x39).w, 6.25);
        assert_eq!(find(0x011D).en, "Ctrl");
        assert_eq!(find(0x0245).en, "Pause");
        assert_eq!(find(0x0148).en, "↑");
        let full = keys("full");
        let numpad = full.iter().find(|k| k.id == 0x4E).expect("numpad plus");
        assert_eq!((numpad.x, numpad.h), (21.5, 2.0));
        let enter = full.iter().find(|k| k.id == 0x011C).expect("numpad enter");
        assert_eq!((enter.x, enter.h), (21.5, 2.0));
    }

    #[test]
    fn overlay_size_scales_with_scale() {
        let a = overlay_size("tkl", &[], 1.0);
        let b = overlay_size("tkl", &[], 1.5);
        assert!(b.x > a.x && b.y > a.y);
        let (w, h) = layout_units("tkl");
        assert!((a.x - (w * BASE_UNIT + PADDING * 2.0)).abs() < 0.01);
        assert!((a.y - (h * BASE_UNIT + PADDING * 2.0)).abs() < 0.01);
    }

    #[test]
    fn compact_selection_keeps_chosen_keys_in_centered_rows() {
        // W, A, S, D -> W centered above the A S D row (T shape).
        let selected = [0x11u16, 0x1E, 0x1F, 0x20];
        let display = display_keys("tkl", &selected);
        assert_eq!(display.keys().len(), 4);
        let (w, h) = display.units();
        assert!((w - 3.0).abs() < 0.001, "width={w}");
        assert!((h - 2.0).abs() < 0.001, "height={h}");
        let find = |id: u16| display.keys().iter().find(|k| k.id == id).unwrap();
        let w_key = find(0x11);
        assert!((w_key.x - 1.0).abs() < 0.001 && w_key.y.abs() < 0.001);
        let a = find(0x1E);
        let s = find(0x1F);
        let d = find(0x20);
        assert!(a.x.abs() < 0.001 && (a.y - 1.0).abs() < 0.001);
        assert!((s.x - 1.0).abs() < 0.001 && (d.x - 2.0).abs() < 0.001);
        let compact = overlay_size("tkl", &selected, 1.0);
        let full = overlay_size("tkl", &[], 1.0);
        assert!(compact.x < full.x && compact.y < full.y);
    }

    #[test]
    fn selection_handles_numpad_tall_keys_and_unknown_ids() {
        // Tall numpad keys are flattened to one normal row in compact mode.
        let tall = display_keys("tkl", &[0x4E]);
        assert_eq!(tall.keys().len(), 1);
        let (tw, th) = tall.units();
        assert!((tw - 1.0).abs() < 0.001 && (th - 1.0).abs() < 0.001);
        assert!((tall.keys()[0].h - 1.0).abs() < 0.001);
        // Two numpad keys on the same physical row pack side by side.
        let pad_row = display_keys("tkl", &[0x4F, 0x50]);
        assert_eq!(pad_row.keys().len(), 2);
        let (w, h) = pad_row.units();
        assert!((w - 2.0).abs() < 0.001, "width={w}");
        assert!((h - 1.0).abs() < 0.001);
        // An unknown-only selection falls back to the full layout.
        let fallback = display_keys("full", &[0xFFFF]);
        assert_eq!(fallback.keys().len(), 104);
        assert!(is_known_key(0x1E) && is_known_key(0x4E) && !is_known_key(0xFFFF));
    }
}
