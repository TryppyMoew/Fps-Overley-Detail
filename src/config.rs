use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::Language;

pub const DEFAULT_FONT_SIZE: i32 = 13;
pub const DEFAULT_COLOR: &str = "#80ff00";
pub const DEFAULT_OPACITY: i32 = 88;
pub const DEFAULT_TOOLS_OPACITY: i32 = 88;
pub const TOOLS_OVERLAY_SCALE_MIN: f32 = 0.6;
pub const TOOLS_OVERLAY_SCALE_MAX: f32 = 2.0;
pub const DEFAULT_CPU_COLOR: &str = "#5aa9ff";
pub const DEFAULT_GPU_COLOR: &str = "#c08bff";
pub const DEFAULT_RAM_COLOR: &str = "#ffb454";
pub const DEFAULT_VRAM_COLOR: &str = "#4fe3ff";

fn default_true() -> bool {
    true
}

fn default_stutter_micro_ms() -> f32 {
    25.0
}

fn default_stutter_freeze_ms() -> f32 {
    50.0
}

fn default_stutter_median_extra_ms() -> f32 {
    8.0
}

fn default_stutter_manual_hotkey() -> String {
    "Ctrl+Alt+S".to_owned()
}

fn default_stutter_schema_version() -> u32 {
    2
}

fn default_restore_page() -> String {
    "overview".to_owned()
}

fn default_window_width() -> i32 {
    800
}

fn default_window_height() -> i32 {
    760
}

fn default_keyboard_overlay_layout() -> String {
    "tkl".to_owned()
}

fn default_overlay_scale() -> f32 {
    1.0
}

fn default_tools_opacity() -> i32 {
    DEFAULT_TOOLS_OPACITY
}

fn default_gamepad_body_opacity() -> i32 {
    100
}

fn default_gamepad_stick_travel() -> i32 {
    100
}

fn normalize_optional_hex(value: &mut String) {
    if value.trim().is_empty() {
        value.clear();
    } else if let Some(normalized) = normalize_hex_color(value) {
        *value = normalized;
    } else {
        value.clear();
    }
}

fn normalize_face_color(value: &mut String) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        value.clear();
    } else if trimmed.eq_ignore_ascii_case("none") {
        *value = "none".to_owned();
    } else if let Some(normalized) = normalize_hex_color(trimmed) {
        *value = normalized;
    } else {
        value.clear();
    }
}

pub const STUTTER_SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphWindowConfig {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Default for GraphWindowConfig {
    fn default() -> Self {
        Self {
            x: 120,
            y: 220,
            width: 320,
            height: 180,
        }
    }
}

pub const LABEL_KEYS: [&str; 8] = ["fps", "frame", "low", "low01", "cpu", "gpu", "vram", "ram"];

pub fn label_hints() -> [&'static str; 8] {
    [
        tr!(
            "FPS row label, up to 32 characters",
            "Подпись строки FPS, до 32 символов"
        ),
        tr!(
            "Frame time row label, up to 32 characters",
            "Подпись времени кадра, до 32 символов"
        ),
        tr!(
            "1% low label, up to 32 characters",
            "Подпись 1% low, до 32 символов"
        ),
        tr!(
            "0.1% low label, up to 32 characters",
            "Подпись 0.1% low, до 32 символов"
        ),
        tr!(
            "CPU name, up to 32 characters",
            "Название процессора, до 32 символов"
        ),
        tr!(
            "GPU name, up to 32 characters",
            "Название видеокарты, до 32 символов"
        ),
        tr!(
            "VRAM label, up to 32 characters",
            "Подпись видеопамяти, до 32 символов"
        ),
        tr!(
            "RAM name, up to 32 characters",
            "Название оперативной памяти, до 32 символов"
        ),
    ]
}

pub fn default_label(key: &str) -> &'static str {
    match key {
        "fps" => "FPS",
        "frame" => "FRAME",
        "low" => "1% LOW",
        "low01" => "0.1% LOW",
        "cpu" => "CPU",
        "gpu" => "GPU",
        "vram" => "VRAM",
        "ram" => "RAM",
        _ => "",
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub process: String,
    /// UI language. Missing keys in older configs fall back to English.
    #[serde(default)]
    pub language: Language,
    pub font_size: i32,
    pub color: String,
    /// Per-block colors. An empty string means the shared `color` is used.
    pub color_cpu: String,
    pub color_gpu: String,
    pub color_ram: String,
    pub color_vram: String,
    /// Single color for the entire overlay: per-block colors are ignored.
    #[serde(default = "default_true")]
    pub unified_color: bool,
    pub opacity: i32,
    pub x: i32,
    pub y: i32,
    #[serde(default = "default_true")]
    pub show_fps: bool,
    pub show_frametime: bool,
    pub show_low: bool,
    pub show_low01: bool,
    pub show_cpu: bool,
    pub show_gpu: bool,
    pub show_ram: bool,
    pub capture_all: bool,
    pub show_cpu_temp: bool,
    pub show_gpu_temp: bool,
    #[serde(default = "default_true")]
    pub show_gpu_hotspot: bool,
    pub show_cpu_mhz: bool,
    pub show_gpu_mhz: bool,
    /// Legacy shared CPU/GPU power toggle. Kept for migrating 1.7 configs.
    pub show_power: bool,
    #[serde(default = "default_true")]
    pub show_cpu_power: bool,
    #[serde(default = "default_true")]
    pub show_gpu_power: bool,
    #[serde(default = "default_true")]
    pub show_gpu_voltage: bool,
    pub show_vram: bool,
    #[serde(default = "default_true")]
    pub show_vram_temp: bool,
    #[serde(default = "default_true")]
    pub show_vram_mhz: bool,
    pub show_graph_logical: bool,
    pub show_graph_physical: bool,
    /// Live graph range: off | 1m | 5m | 15m.
    pub graph_range: String,
    pub graph_logical: GraphWindowConfig,
    pub graph_physical: GraphWindowConfig,
    pub overlay_mode: String,
    /// Overlay layout: classic | panel | compact.
    pub overlay_style: String,
    pub manual_labels: HashMap<String, String>,
    /// Highlight and auto-kill threshold for the Video Memory page, MB.
    pub vram_threshold_mb: i32,
    /// Background auto-refresh for the video memory table.
    pub vram_auto_refresh: bool,
    /// Process names watched by the background watcher.
    pub watch_processes: Vec<String>,
    /// Stutter analysis master switch.
    #[serde(default = "default_true")]
    pub stutter_enabled: bool,
    /// Frames at least this long (and >= median + extra) are micro-stutters.
    #[serde(default = "default_stutter_micro_ms")]
    pub stutter_micro_ms: f32,
    /// Frames at least this long (and >= median + extra) are freezes.
    #[serde(default = "default_stutter_freeze_ms")]
    pub stutter_freeze_ms: f32,
    /// Required margin above the prior 5 s median.
    #[serde(default = "default_stutter_median_extra_ms")]
    pub stutter_median_extra_ms: f32,
    /// Configurable hotkey for "I saw a freeze".
    #[serde(default = "default_stutter_manual_hotkey")]
    pub stutter_manual_hotkey: String,
    /// Show the freeze line in the overlay.
    #[serde(default = "default_true")]
    pub stutter_overlay_line: bool,
    /// Play a system sound on a freeze.
    #[serde(default)]
    pub stutter_sound: bool,
    /// One-time migration marker for the stutter settings schema.
    #[serde(default = "default_stutter_schema_version")]
    pub stutter_schema_version: u32,
    /// Session restore: main UI page, e.g. "overview" or "graphs".
    #[serde(default = "default_restore_page")]
    pub restore_page: String,
    /// Session restore: whether the overlay hotkey toggle was on.
    #[serde(default = "default_true")]
    pub restore_overlay_enabled: bool,
    /// Session restore: capture was running when the app closed.
    #[serde(default)]
    pub restore_capture_active: bool,
    /// Session restore: overlay move mode was active when the app closed.
    #[serde(default)]
    pub restore_move_mode: bool,
    /// Main window outer position (egui points). None = center on startup.
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    /// Main window inner size (egui points).
    #[serde(default = "default_window_width")]
    pub window_width: i32,
    #[serde(default = "default_window_height")]
    pub window_height: i32,
    /// Session restore: main window was maximized.
    #[serde(default)]
    pub window_maximized: bool,
    /// Offer to start FOD at Windows logon in the light dormant tray mode.
    #[serde(default)]
    pub autostart: bool,
    /// Tools: floating live keyboard overlay.
    #[serde(default)]
    pub keyboard_overlay: bool,
    /// Tools: show per-key hold time in ms (key down -> key up).
    #[serde(default = "default_true")]
    pub keyboard_overlay_show_ms: bool,
    /// Keyboard overlay layout: tkl (87 keys) | full (104 keys).
    #[serde(default = "default_keyboard_overlay_layout")]
    pub keyboard_overlay_layout: String,
    #[serde(default = "default_overlay_scale")]
    pub keyboard_overlay_scale: f32,
    /// None = default bottom-center of the primary work area.
    #[serde(default)]
    pub keyboard_overlay_x: Option<i32>,
    #[serde(default)]
    pub keyboard_overlay_y: Option<i32>,
    /// Empty = all physical keyboards; otherwise a raw device path.
    #[serde(default)]
    pub keyboard_overlay_device: String,
    /// Scan-code ids of the keys shown on the keyboard overlay. Empty = all keys.
    #[serde(default)]
    pub keyboard_overlay_keys: Vec<u16>,
    /// Background opacity of the keyboard overlay, 0-100 %.
    #[serde(default = "default_tools_opacity")]
    pub keyboard_overlay_opacity: i32,
    /// Tools: floating live gamepad overlay.
    #[serde(default)]
    pub gamepad_overlay: bool,
    #[serde(default = "default_overlay_scale")]
    pub gamepad_overlay_scale: f32,
    /// Background opacity of the gamepad overlay, 0-100 %.
    #[serde(default = "default_tools_opacity")]
    pub gamepad_overlay_opacity: i32,
    /// None = default bottom-right of the primary work area.
    #[serde(default)]
    pub gamepad_overlay_x: Option<i32>,
    #[serde(default)]
    pub gamepad_overlay_y: Option<i32>,
    /// Empty = auto (first physical controller); otherwise a device id.
    #[serde(default)]
    pub gamepad_overlay_device: String,
    /// Gamepad customization: opacity of the controller body, 0-100 %.
    #[serde(default = "default_gamepad_body_opacity")]
    pub gamepad_overlay_body_opacity: i32,
    /// Stick marker travel multipliers in percent (0-200), applied to both sticks.
    #[serde(default = "default_gamepad_stick_travel")]
    pub gamepad_overlay_stick_x: i32,
    #[serde(default = "default_gamepad_stick_travel")]
    pub gamepad_overlay_stick_y: i32,
    /// Empty = built-in color.
    #[serde(default)]
    pub gamepad_overlay_body_color: String,
    #[serde(default)]
    pub gamepad_overlay_contour_color: String,
    #[serde(default)]
    pub gamepad_overlay_bumper_color: String,
    #[serde(default)]
    pub gamepad_overlay_trigger_color: String,
    #[serde(default)]
    pub gamepad_overlay_stick_color: String,
    #[serde(default)]
    pub gamepad_overlay_dpad_color: String,
    /// Face button settings: empty = standard, "none" = no color, "#rrggbb" = custom.
    #[serde(default)]
    pub gamepad_overlay_face_x: String,
    #[serde(default)]
    pub gamepad_overlay_face_y: String,
    #[serde(default)]
    pub gamepad_overlay_face_b: String,
    #[serde(default)]
    pub gamepad_overlay_face_a: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            process: String::new(),
            language: Language::English,
            font_size: DEFAULT_FONT_SIZE,
            color: DEFAULT_COLOR.to_owned(),
            color_cpu: String::new(),
            color_gpu: String::new(),
            color_ram: String::new(),
            color_vram: String::new(),
            unified_color: true,
            opacity: DEFAULT_OPACITY,
            x: 30,
            y: 30,
            show_fps: true,
            show_frametime: true,
            show_low: true,
            show_low01: true,
            show_cpu: true,
            show_gpu: true,
            show_ram: false,
            capture_all: false,
            show_cpu_temp: true,
            show_gpu_temp: true,
            show_gpu_hotspot: true,
            show_cpu_mhz: false,
            show_gpu_mhz: false,
            show_power: true,
            show_cpu_power: true,
            show_gpu_power: true,
            show_gpu_voltage: true,
            show_vram: true,
            show_vram_temp: true,
            show_vram_mhz: true,
            show_graph_logical: false,
            show_graph_physical: false,
            graph_range: "1m".to_owned(),
            graph_logical: GraphWindowConfig::default(),
            graph_physical: GraphWindowConfig {
                x: 400,
                ..Default::default()
            },
            overlay_mode: "auto".to_owned(),
            overlay_style: "classic".to_owned(),
            manual_labels: HashMap::new(),
            vram_threshold_mb: 300,
            vram_auto_refresh: false,
            watch_processes: Vec::new(),
            stutter_enabled: true,
            stutter_micro_ms: 25.0,
            stutter_freeze_ms: 50.0,
            stutter_median_extra_ms: 8.0,
            stutter_manual_hotkey: default_stutter_manual_hotkey(),
            stutter_overlay_line: true,
            stutter_sound: false,
            stutter_schema_version: STUTTER_SCHEMA_VERSION,
            restore_page: default_restore_page(),
            restore_overlay_enabled: true,
            restore_capture_active: false,
            restore_move_mode: false,
            window_x: None,
            window_y: None,
            window_width: default_window_width(),
            window_height: default_window_height(),
            window_maximized: false,
            autostart: false,
            keyboard_overlay: false,
            keyboard_overlay_show_ms: true,
            keyboard_overlay_layout: default_keyboard_overlay_layout(),
            keyboard_overlay_scale: 1.0,
            keyboard_overlay_x: None,
            keyboard_overlay_y: None,
            keyboard_overlay_device: String::new(),
            keyboard_overlay_keys: Vec::new(),
            keyboard_overlay_opacity: DEFAULT_TOOLS_OPACITY,
            gamepad_overlay: false,
            gamepad_overlay_scale: 1.0,
            gamepad_overlay_opacity: DEFAULT_TOOLS_OPACITY,
            gamepad_overlay_x: None,
            gamepad_overlay_y: None,
            gamepad_overlay_device: String::new(),
            gamepad_overlay_body_opacity: 100,
            gamepad_overlay_stick_x: 100,
            gamepad_overlay_stick_y: 100,
            gamepad_overlay_body_color: String::new(),
            gamepad_overlay_contour_color: String::new(),
            gamepad_overlay_bumper_color: String::new(),
            gamepad_overlay_trigger_color: String::new(),
            gamepad_overlay_stick_color: String::new(),
            gamepad_overlay_dpad_color: String::new(),
            gamepad_overlay_face_x: String::new(),
            gamepad_overlay_face_y: String::new(),
            gamepad_overlay_face_b: String::new(),
            gamepad_overlay_face_a: String::new(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let cfg = Self::load_from_disk();
        crate::i18n::set(cfg.language);
        cfg
    }

    fn load_from_disk() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Some(mut value) = parse_config_json(&text) else {
            return Self::default();
        };
        let mut migrated = false;
        // 1.8: power was split into CPU/GPU and hot spot got its own toggle.
        // Old configs do not contain the new keys — carry values over from 1.7.
        if let Some(object) = value.as_object_mut() {
            let legacy_power = object
                .get("show_power")
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
            let legacy_gpu_temp = object
                .get("show_gpu_temp")
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
            if !object.contains_key("show_cpu_power") {
                object.insert(
                    "show_cpu_power".to_owned(),
                    serde_json::Value::Bool(legacy_power),
                );
            }
            if !object.contains_key("show_gpu_power") {
                object.insert(
                    "show_gpu_power".to_owned(),
                    serde_json::Value::Bool(legacy_power),
                );
            }
            if !object.contains_key("show_gpu_hotspot") {
                object.insert(
                    "show_gpu_hotspot".to_owned(),
                    serde_json::Value::Bool(legacy_gpu_temp),
                );
            }

            // 1.10.6: the ratio-based stutter model was replaced by millisecond
            // thresholds. Keep the user's master switch and overlay toggles, but
            // reset the thresholds once and preserve the old config as .bak.
            let schema = object
                .get("stutter_schema_version")
                .and_then(|value| value.as_u64())
                .unwrap_or(0) as u32;
            if schema < STUTTER_SCHEMA_VERSION {
                let _ = backup_file(&path);
                for key in [
                    "stutter_micro_ratio",
                    "stutter_freeze_ratio",
                    "stutter_min_freeze_ms",
                    "stutter_buffer_secs",
                    "stutter_micro_ms",
                    "stutter_freeze_ms",
                    "stutter_median_extra_ms",
                    "stutter_manual_hotkey",
                ] {
                    object.remove(key);
                }
                object.insert(
                    "stutter_schema_version".to_owned(),
                    serde_json::Value::from(STUTTER_SCHEMA_VERSION),
                );
                migrated = true;
            }
        }
        let mut cfg: Self = serde_json::from_value(value).unwrap_or_default();
        cfg.normalize();
        if migrated {
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }

    pub fn normalize(&mut self) {
        self.font_size = self.font_size.clamp(8, 28);
        self.opacity = self.opacity.clamp(0, 100);
        self.color = normalize_hex_color(&self.color).unwrap_or_else(|| DEFAULT_COLOR.to_owned());
        for value in [
            &mut self.color_cpu,
            &mut self.color_gpu,
            &mut self.color_ram,
            &mut self.color_vram,
        ] {
            if value.trim().is_empty() {
                value.clear();
            } else if let Some(normalized) = normalize_hex_color(value) {
                *value = normalized;
            } else {
                value.clear();
            }
        }
        self.x = self.x.clamp(-10000, 10000);
        self.y = self.y.clamp(-10000, 10000);
        if self.overlay_mode != "manual" {
            self.overlay_mode = "auto".to_owned();
        }
        if !matches!(self.overlay_style.as_str(), "classic" | "panel" | "compact") {
            self.overlay_style = "classic".to_owned();
        }
        if !matches!(self.graph_range.as_str(), "off" | "1m" | "5m" | "15m") {
            self.graph_range = "1m".to_owned();
        }
        for graph in [&mut self.graph_logical, &mut self.graph_physical] {
            graph.width = graph.width.clamp(200, 800);
            graph.height = graph.height.clamp(100, 500);
            graph.x = graph.x.clamp(-10000, 10000);
            graph.y = graph.y.clamp(-10000, 10000);
        }
        self.manual_labels
            .retain(|key, _| LABEL_KEYS.contains(&key.as_str()));
        for key in LABEL_KEYS {
            if let Some(value) = self.manual_labels.get_mut(key) {
                if validate_label(value).is_err() {
                    *value = default_label(key).to_owned();
                }
            }
        }
        self.vram_threshold_mb = self.vram_threshold_mb.clamp(16, 65_536);
        self.watch_processes.retain(|name| {
            let trimmed = name.trim();
            !trimmed.is_empty()
                && trimmed.chars().count() <= 260
                && !trimmed.chars().any(|ch| ch.is_control())
        });
        for name in &mut self.watch_processes {
            *name = name.trim().to_owned();
        }
        self.watch_processes.sort_by_key(|name| name.to_lowercase());
        self.watch_processes
            .dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        self.watch_processes.truncate(32);
        self.stutter_micro_ms = self.stutter_micro_ms.clamp(25.0, 49.9);
        self.stutter_freeze_ms = self
            .stutter_freeze_ms
            .clamp(self.stutter_micro_ms.max(25.0) + 0.1, 1000.0)
            .max(50.0);
        self.stutter_median_extra_ms = self.stutter_median_extra_ms.clamp(8.0, 100.0);
        self.stutter_manual_hotkey = normalize_stutter_hotkey(&self.stutter_manual_hotkey);
        self.stutter_schema_version = STUTTER_SCHEMA_VERSION;
        if !matches!(
            self.restore_page.as_str(),
            "overview" | "win" | "capture" | "vram" | "overlay" | "graphs" | "stutter"
        ) {
            self.restore_page = default_restore_page();
        }
        self.window_width = self.window_width.clamp(740, 16_384);
        self.window_height = self.window_height.clamp(620, 16_384);
        match (self.window_x, self.window_y) {
            (Some(x), Some(y)) => {
                self.window_x = Some(x.clamp(-32_000, 32_000));
                self.window_y = Some(y.clamp(-32_000, 32_000));
            }
            _ => {
                self.window_x = None;
                self.window_y = None;
            }
        }
        if !matches!(self.keyboard_overlay_layout.as_str(), "tkl" | "full") {
            self.keyboard_overlay_layout = default_keyboard_overlay_layout();
        }
        for scale in [
            &mut self.keyboard_overlay_scale,
            &mut self.gamepad_overlay_scale,
        ] {
            if !scale.is_finite() {
                *scale = 1.0;
            }
            *scale = scale.clamp(TOOLS_OVERLAY_SCALE_MIN, TOOLS_OVERLAY_SCALE_MAX);
        }
        self.keyboard_overlay_opacity = self.keyboard_overlay_opacity.clamp(0, 100);
        self.gamepad_overlay_opacity = self.gamepad_overlay_opacity.clamp(0, 100);
        self.gamepad_overlay_body_opacity = self.gamepad_overlay_body_opacity.clamp(0, 100);
        self.gamepad_overlay_stick_x = self.gamepad_overlay_stick_x.clamp(0, 200);
        self.gamepad_overlay_stick_y = self.gamepad_overlay_stick_y.clamp(0, 200);
        for value in [
            &mut self.gamepad_overlay_body_color,
            &mut self.gamepad_overlay_contour_color,
            &mut self.gamepad_overlay_bumper_color,
            &mut self.gamepad_overlay_trigger_color,
            &mut self.gamepad_overlay_stick_color,
            &mut self.gamepad_overlay_dpad_color,
        ] {
            normalize_optional_hex(value);
        }
        for value in [
            &mut self.gamepad_overlay_face_x,
            &mut self.gamepad_overlay_face_y,
            &mut self.gamepad_overlay_face_b,
            &mut self.gamepad_overlay_face_a,
        ] {
            normalize_face_color(value);
        }
        self.keyboard_overlay_keys
            .retain(|id| crate::keyboard_overlay::is_known_key(*id));
        self.keyboard_overlay_keys.sort_unstable();
        self.keyboard_overlay_keys.dedup();
        for (x, y) in [
            (&mut self.keyboard_overlay_x, &mut self.keyboard_overlay_y),
            (&mut self.gamepad_overlay_x, &mut self.gamepad_overlay_y),
        ] {
            match (*x, *y) {
                (Some(xv), Some(yv)) => {
                    *x = Some(xv.clamp(-32_000, 32_000));
                    *y = Some(yv.clamp(-32_000, 32_000));
                }
                _ => {
                    *x = None;
                    *y = None;
                }
            }
        }
        for device in [
            &mut self.keyboard_overlay_device,
            &mut self.gamepad_overlay_device,
        ] {
            *device = device.trim().to_owned();
            if device.chars().count() > 1024 || device.chars().any(|c| c.is_control()) {
                device.clear();
            }
        }
    }

    /// Tools overlays are opt-in for each UI session: clear the persisted
    /// on/off flags on launch while keeping all layout and device settings.
    /// Returns true when a stored flag was on.
    pub fn reset_tools_overlays_for_startup(&mut self) -> bool {
        let was_enabled = self.keyboard_overlay || self.gamepad_overlay;
        self.keyboard_overlay = false;
        self.gamepad_overlay = false;
        was_enabled
    }

    pub fn gamepad_customization_is_default(&self) -> bool {
        self.gamepad_overlay_body_opacity == 100
            && self.gamepad_overlay_stick_x == 100
            && self.gamepad_overlay_stick_y == 100
            && self.gamepad_overlay_body_color.is_empty()
            && self.gamepad_overlay_contour_color.is_empty()
            && self.gamepad_overlay_bumper_color.is_empty()
            && self.gamepad_overlay_trigger_color.is_empty()
            && self.gamepad_overlay_stick_color.is_empty()
            && self.gamepad_overlay_dpad_color.is_empty()
            && self.gamepad_overlay_face_x.is_empty()
            && self.gamepad_overlay_face_y.is_empty()
            && self.gamepad_overlay_face_b.is_empty()
            && self.gamepad_overlay_face_a.is_empty()
    }

    /// Restores the stock gamepad look without touching overlay size,
    /// background opacity, position or the selected device.
    pub fn reset_gamepad_customization(&mut self) -> bool {
        if self.gamepad_customization_is_default() {
            return false;
        }
        self.gamepad_overlay_body_opacity = 100;
        self.gamepad_overlay_stick_x = 100;
        self.gamepad_overlay_stick_y = 100;
        self.gamepad_overlay_body_color.clear();
        self.gamepad_overlay_contour_color.clear();
        self.gamepad_overlay_bumper_color.clear();
        self.gamepad_overlay_trigger_color.clear();
        self.gamepad_overlay_stick_color.clear();
        self.gamepad_overlay_dpad_color.clear();
        self.gamepad_overlay_face_x.clear();
        self.gamepad_overlay_face_y.clear();
        self.gamepad_overlay_face_b.clear();
        self.gamepad_overlay_face_a.clear();
        true
    }

    pub fn manual_mode(&self) -> bool {
        self.overlay_mode == "manual"
    }

    /// Final block color: shared when unified color is on or no custom color is set.
    pub fn color_hex(&self, key: &str) -> String {
        let global = normalize_hex_color(&self.color).unwrap_or_else(|| DEFAULT_COLOR.to_owned());
        if self.unified_color {
            return global;
        }
        let (raw, fallback) = match key {
            "cpu" => (&self.color_cpu, DEFAULT_CPU_COLOR),
            "gpu" => (&self.color_gpu, DEFAULT_GPU_COLOR),
            "ram" => (&self.color_ram, DEFAULT_RAM_COLOR),
            "vram" => (&self.color_vram, DEFAULT_VRAM_COLOR),
            _ => return global,
        };
        normalize_hex_color(raw).unwrap_or_else(|| fallback.to_owned())
    }

    pub fn set_component_color(&mut self, key: &str, color: &str) {
        let value = normalize_hex_color(color).unwrap_or_default();
        match key {
            "cpu" => self.color_cpu = value,
            "gpu" => self.color_gpu = value,
            "ram" => self.color_ram = value,
            "vram" => self.color_vram = value,
            _ => {}
        }
    }

    pub fn label(&self, key: &str) -> String {
        if self.manual_mode() {
            self.manual_labels
                .get(key)
                .cloned()
                .unwrap_or_else(|| default_label(key).to_owned())
        } else {
            default_label(key).to_owned()
        }
    }

    pub fn fill_manual_labels(&mut self) {
        for key in LABEL_KEYS {
            self.manual_labels
                .entry(key.to_owned())
                .or_insert_with(|| default_label(key).to_owned());
        }
    }

    /// The only visibility source for every overlay style. Do not add per-mode copies:
    /// Classic, Panel and Compact must all read this snapshot.
    pub fn overlay_visibility(&self) -> OverlayVisibility {
        OverlayVisibility {
            cpu: self.show_cpu,
            cpu_temp: self.show_cpu_temp,
            cpu_mhz: self.show_cpu_mhz,
            cpu_power: self.show_cpu_power,
            gpu: self.show_gpu,
            gpu_temp: self.show_gpu_temp,
            gpu_hotspot: self.show_gpu_hotspot,
            gpu_mhz: self.show_gpu_mhz,
            gpu_power: self.show_gpu_power,
            gpu_voltage: self.show_gpu_voltage,
            vram: self.show_vram,
            vram_temp: self.show_vram_temp,
            vram_mhz: self.show_vram_mhz,
            ram: self.show_ram,
        }
    }
}

/// Shared component/sub-metric visibility for all overlay layouts.
#[derive(Clone, Copy, Debug)]
pub struct OverlayVisibility {
    pub cpu: bool,
    pub cpu_temp: bool,
    pub cpu_mhz: bool,
    pub cpu_power: bool,
    pub gpu: bool,
    pub gpu_temp: bool,
    pub gpu_hotspot: bool,
    pub gpu_mhz: bool,
    pub gpu_power: bool,
    pub gpu_voltage: bool,
    pub vram: bool,
    pub vram_temp: bool,
    pub vram_mhz: bool,
    pub ram: bool,
}

pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
        std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData/Roaming"))
    })?;
    Some(base.join("FPSOverlay").join("config.json"))
}

/// Copy a file to the first free `.bak`, `.bak.1`, ... path. Never destroys data.
pub fn backup_file(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let base = path.with_extension(format!(
        "{}.bak",
        path.extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
    ));
    let mut target = base.clone();
    let mut index = 1u32;
    while target.exists() {
        target = PathBuf::from(format!("{}.{}", base.display(), index));
        index += 1;
        if index > 999 {
            return None;
        }
    }
    fs::copy(path, &target).ok()?;
    Some(target)
}

pub fn normalize_stutter_hotkey(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return default_stutter_manual_hotkey();
    }
    let mut parts = trimmed
        .split('+')
        .map(|part| part.trim().to_owned())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        return default_stutter_manual_hotkey();
    }
    let key = parts.pop().unwrap_or_default().to_uppercase();
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    for modifier in parts {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => return default_stutter_manual_hotkey(),
        }
    }
    let valid_key = (key.len() == 1 && key.chars().all(|ch| ch.is_ascii_alphanumeric()))
        || (key.starts_with('F')
            && key[1..]
                .parse::<u8>()
                .map(|n| (1..=12).contains(&n))
                .unwrap_or(false));
    if !ctrl || !valid_key {
        return default_stutter_manual_hotkey();
    }
    let mut result = String::from("Ctrl+");
    if alt {
        result.push_str("Alt+");
    }
    if shift {
        result.push_str("Shift+");
    }
    result.push_str(&key);
    result
}

pub fn normalize_hex_color(text: &str) -> Option<String> {
    let s = text.trim().trim_start_matches('#');
    let (r, g, b) = match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1].repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&s[1..2].repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&s[2..3].repeat(2), 16).ok()?;
            (r, g, b)
        }
        6 | 8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            (r, g, b)
        }
        _ => return None,
    };
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

pub fn hex_to_rgb(text: &str) -> (u8, u8, u8) {
    let normalized = normalize_hex_color(text).unwrap_or_else(|| DEFAULT_COLOR.to_owned());
    let s = normalized.trim_start_matches('#');
    (
        u8::from_str_radix(&s[0..2], 16).unwrap_or(0x39),
        u8::from_str_radix(&s[2..4], 16).unwrap_or(0xff),
        u8::from_str_radix(&s[4..6], 16).unwrap_or(0x88),
    )
}

pub fn validate_label(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(tr!("Enter a value", "Введите значение").to_owned());
    }
    if trimmed.chars().count() > 32 {
        return Err(tr!("No more than 32 characters", "Не более 32 символов").to_owned());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(tr!("Invalid characters", "Недопустимые символы").to_owned());
    }
    Ok(trimmed.to_owned())
}

/// Parses a saved config, ignoring the UTF-8 BOM some Windows editors add.
fn parse_config_json(text: &str) -> Option<serde_json::Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_with_bom_is_not_reset() {
        let value = parse_config_json("\u{feff}{\"opacity\": 42}").expect("config should parse");
        assert_eq!(value["opacity"], 42);
    }

    #[test]
    fn session_restore_fields_default_for_old_configs() {
        let cfg: Config = serde_json::from_str("{\"opacity\": 42}").expect("config should parse");
        assert_eq!(cfg.opacity, 42);
        assert_eq!(cfg.restore_page, "overview");
        assert!(cfg.restore_overlay_enabled);
        assert!(!cfg.restore_capture_active);
        assert!(!cfg.restore_move_mode);
        assert_eq!(cfg.window_x, None);
        assert_eq!(cfg.window_y, None);
        assert_eq!(cfg.window_width, 800);
        assert_eq!(cfg.window_height, 760);
        assert!(!cfg.window_maximized);
        assert!(!cfg.autostart);
    }

    #[test]
    fn session_restore_fields_round_trip_and_normalize() {
        let mut cfg = Config::default();
        cfg.restore_page = "graphs".to_owned();
        cfg.restore_overlay_enabled = false;
        cfg.restore_capture_active = true;
        cfg.restore_move_mode = true;
        cfg.window_x = Some(123);
        cfg.window_y = Some(-45);
        cfg.window_width = 1024;
        cfg.window_height = 700;
        cfg.window_maximized = true;
        cfg.autostart = true;
        let text = serde_json::to_string(&cfg).expect("config should serialize");
        let parsed: Config = serde_json::from_str(&text).expect("config should parse");
        assert_eq!(parsed.restore_page, "graphs");
        assert!(!parsed.restore_overlay_enabled);
        assert!(parsed.restore_capture_active);
        assert!(parsed.restore_move_mode);
        assert_eq!(parsed.window_x, Some(123));
        assert_eq!(parsed.window_y, Some(-45));
        assert_eq!(parsed.window_width, 1024);
        assert_eq!(parsed.window_height, 700);
        assert!(parsed.window_maximized);
        assert!(parsed.autostart);

        let mut bad = Config::default();
        bad.restore_page = "nope".to_owned();
        bad.window_x = Some(5);
        bad.window_y = None;
        bad.window_width = 10;
        bad.window_height = 10;
        bad.normalize();
        assert_eq!(bad.restore_page, "overview");
        assert_eq!(bad.window_x, None);
        assert_eq!(bad.window_y, None);
        assert_eq!(bad.window_width, 740);
        assert_eq!(bad.window_height, 620);
    }

    #[test]
    fn tools_fields_default_for_old_configs() {
        let cfg: Config = serde_json::from_str("{\"opacity\": 42}").expect("config should parse");
        assert_eq!(cfg.opacity, 42);
        assert!(!cfg.keyboard_overlay);
        assert!(cfg.keyboard_overlay_show_ms);
        assert_eq!(cfg.keyboard_overlay_layout, "tkl");
        assert_eq!(cfg.keyboard_overlay_scale, 1.0);
        assert_eq!(cfg.keyboard_overlay_x, None);
        assert_eq!(cfg.keyboard_overlay_y, None);
        assert_eq!(cfg.keyboard_overlay_device, "");
        assert!(cfg.keyboard_overlay_keys.is_empty());
        assert_eq!(cfg.keyboard_overlay_opacity, 88);
        assert!(!cfg.gamepad_overlay);
        assert_eq!(cfg.gamepad_overlay_scale, 1.0);
        assert_eq!(cfg.gamepad_overlay_opacity, 88);
        assert_eq!(cfg.gamepad_overlay_x, None);
        assert_eq!(cfg.gamepad_overlay_y, None);
        assert_eq!(cfg.gamepad_overlay_device, "");
        assert_eq!(cfg.gamepad_overlay_body_opacity, 100);
        assert_eq!(cfg.gamepad_overlay_stick_x, 100);
        assert_eq!(cfg.gamepad_overlay_stick_y, 100);
        assert_eq!(cfg.gamepad_overlay_body_color, "");
        assert_eq!(cfg.gamepad_overlay_contour_color, "");
        assert_eq!(cfg.gamepad_overlay_bumper_color, "");
        assert_eq!(cfg.gamepad_overlay_trigger_color, "");
        assert_eq!(cfg.gamepad_overlay_stick_color, "");
        assert_eq!(cfg.gamepad_overlay_dpad_color, "");
        assert_eq!(cfg.gamepad_overlay_face_x, "");
        assert_eq!(cfg.gamepad_overlay_face_y, "");
        assert_eq!(cfg.gamepad_overlay_face_b, "");
        assert_eq!(cfg.gamepad_overlay_face_a, "");
    }

    #[test]
    fn tools_fields_round_trip_and_normalize() {
        let mut cfg = Config::default();
        cfg.keyboard_overlay = true;
        cfg.keyboard_overlay_show_ms = false;
        cfg.keyboard_overlay_layout = "full".to_owned();
        cfg.keyboard_overlay_scale = 1.35;
        cfg.keyboard_overlay_x = Some(-120);
        cfg.keyboard_overlay_y = Some(640);
        cfg.keyboard_overlay_device = "  \\\\?\\HID#VID_0C45&PID_80B7  ".to_owned();
        cfg.keyboard_overlay_keys = vec![0x1E, 0x11, 0x1E, 0x011D, 0x4E];
        cfg.keyboard_overlay_opacity = 35;
        cfg.gamepad_overlay = true;
        cfg.gamepad_overlay_scale = 0.8;
        cfg.gamepad_overlay_opacity = 100;
        cfg.gamepad_overlay_x = Some(900);
        cfg.gamepad_overlay_y = Some(-40);
        cfg.gamepad_overlay_device = "xinput:0".to_owned();
        let text = serde_json::to_string(&cfg).expect("config should serialize");
        let mut parsed: Config = serde_json::from_str(&text).expect("config should parse");
        parsed.normalize();
        assert!(parsed.keyboard_overlay);
        assert!(!parsed.keyboard_overlay_show_ms);
        assert_eq!(parsed.keyboard_overlay_layout, "full");
        assert_eq!(parsed.keyboard_overlay_scale, 1.35);
        assert_eq!(parsed.keyboard_overlay_x, Some(-120));
        assert_eq!(parsed.keyboard_overlay_y, Some(640));
        assert_eq!(
            parsed.keyboard_overlay_device,
            "\\\\?\\HID#VID_0C45&PID_80B7"
        );
        assert!(parsed.keyboard_overlay_keys == vec![0x11, 0x1E, 0x4E, 0x011D]);
        assert_eq!(parsed.keyboard_overlay_opacity, 35);
        assert!(parsed.gamepad_overlay);
        assert_eq!(parsed.gamepad_overlay_scale, 0.8);
        assert_eq!(parsed.gamepad_overlay_opacity, 100);
        assert_eq!(parsed.gamepad_overlay_x, Some(900));
        assert_eq!(parsed.gamepad_overlay_y, Some(-40));
        assert_eq!(parsed.gamepad_overlay_device, "xinput:0");

        let mut bad = Config::default();
        bad.keyboard_overlay_layout = "numpad-only".to_owned();
        bad.keyboard_overlay_scale = f32::NAN;
        bad.gamepad_overlay_scale = 99.0;
        bad.keyboard_overlay_x = Some(5);
        bad.keyboard_overlay_y = None;
        bad.gamepad_overlay_x = None;
        bad.gamepad_overlay_y = Some(10);
        bad.keyboard_overlay_device = "bad\ncontrol".to_owned();
        bad.keyboard_overlay_keys = vec![0x1E, 0xFFFF, 0xFFFF, 0x0000, 0x1E];
        bad.keyboard_overlay_opacity = 150;
        bad.gamepad_overlay_opacity = -5;
        bad.gamepad_overlay_device = "  xinput:1  ".to_owned();
        bad.normalize();
        assert_eq!(bad.keyboard_overlay_layout, "tkl");
        assert_eq!(bad.keyboard_overlay_scale, 1.0);
        assert_eq!(bad.gamepad_overlay_scale, 2.0);
        assert_eq!(bad.keyboard_overlay_x, None);
        assert_eq!(bad.keyboard_overlay_y, None);
        assert_eq!(bad.gamepad_overlay_x, None);
        assert_eq!(bad.gamepad_overlay_y, None);
        assert_eq!(bad.keyboard_overlay_device, "");
        assert_eq!(bad.keyboard_overlay_keys, vec![0x1E]);
        assert_eq!(bad.keyboard_overlay_opacity, 100);
        assert_eq!(bad.gamepad_overlay_opacity, 0);
        assert_eq!(bad.gamepad_overlay_device, "xinput:1");
    }

    #[test]
    fn startup_clears_tools_overlay_toggles_but_keeps_settings() {
        let mut cfg = Config::default();
        assert!(!cfg.reset_tools_overlays_for_startup());
        cfg.keyboard_overlay = true;
        cfg.keyboard_overlay_show_ms = false;
        cfg.keyboard_overlay_layout = "full".to_owned();
        cfg.keyboard_overlay_scale = 1.35;
        cfg.keyboard_overlay_opacity = 45;
        cfg.keyboard_overlay_x = Some(120);
        cfg.keyboard_overlay_y = Some(340);
        cfg.keyboard_overlay_device = "keyboard-1".to_owned();
        cfg.keyboard_overlay_keys = vec![0x11, 0x1E];
        cfg.gamepad_overlay = true;
        cfg.gamepad_overlay_scale = 0.8;
        cfg.gamepad_overlay_opacity = 70;
        cfg.gamepad_overlay_x = Some(900);
        cfg.gamepad_overlay_y = Some(500);
        cfg.gamepad_overlay_device = "xinput:1".to_owned();
        cfg.gamepad_overlay_body_opacity = 40;
        cfg.gamepad_overlay_stick_x = 150;
        cfg.gamepad_overlay_stick_y = 70;
        cfg.gamepad_overlay_body_color = "#112233".to_owned();
        cfg.gamepad_overlay_contour_color = "#445566".to_owned();
        cfg.gamepad_overlay_bumper_color = "#778899".to_owned();
        cfg.gamepad_overlay_trigger_color = "#aabbcc".to_owned();
        cfg.gamepad_overlay_stick_color = "#ddeeff".to_owned();
        cfg.gamepad_overlay_dpad_color = "#123456".to_owned();
        cfg.gamepad_overlay_face_x = "none".to_owned();
        cfg.gamepad_overlay_face_y = "#abcdef".to_owned();
        cfg.gamepad_overlay_face_b = "none".to_owned();
        cfg.gamepad_overlay_face_a = "#00ff88".to_owned();

        assert!(cfg.reset_tools_overlays_for_startup());
        assert!(!cfg.keyboard_overlay);
        assert!(!cfg.gamepad_overlay);
        assert!(!cfg.keyboard_overlay_show_ms);
        assert_eq!(cfg.keyboard_overlay_layout, "full");
        assert_eq!(cfg.keyboard_overlay_scale, 1.35);
        assert_eq!(cfg.keyboard_overlay_opacity, 45);
        assert_eq!(cfg.keyboard_overlay_x, Some(120));
        assert_eq!(cfg.keyboard_overlay_y, Some(340));
        assert_eq!(cfg.keyboard_overlay_device, "keyboard-1");
        assert_eq!(cfg.keyboard_overlay_keys, vec![0x11, 0x1E]);
        assert_eq!(cfg.gamepad_overlay_scale, 0.8);
        assert_eq!(cfg.gamepad_overlay_opacity, 70);
        assert_eq!(cfg.gamepad_overlay_x, Some(900));
        assert_eq!(cfg.gamepad_overlay_y, Some(500));
        assert_eq!(cfg.gamepad_overlay_device, "xinput:1");
        assert_eq!(cfg.gamepad_overlay_body_opacity, 40);
        assert_eq!(cfg.gamepad_overlay_stick_x, 150);
        assert_eq!(cfg.gamepad_overlay_stick_y, 70);
        assert_eq!(cfg.gamepad_overlay_body_color, "#112233");
        assert_eq!(cfg.gamepad_overlay_contour_color, "#445566");
        assert_eq!(cfg.gamepad_overlay_bumper_color, "#778899");
        assert_eq!(cfg.gamepad_overlay_trigger_color, "#aabbcc");
        assert_eq!(cfg.gamepad_overlay_stick_color, "#ddeeff");
        assert_eq!(cfg.gamepad_overlay_dpad_color, "#123456");
        assert_eq!(cfg.gamepad_overlay_face_x, "none");
        assert_eq!(cfg.gamepad_overlay_face_y, "#abcdef");
        assert_eq!(cfg.gamepad_overlay_face_b, "none");
        assert_eq!(cfg.gamepad_overlay_face_a, "#00ff88");
    }

    #[test]
    fn gamepad_customization_reset_keeps_other_settings() {
        let mut cfg = Config::default();
        assert!(cfg.gamepad_customization_is_default());
        assert!(!cfg.reset_gamepad_customization());
        cfg.gamepad_overlay = true;
        cfg.gamepad_overlay_scale = 1.4;
        cfg.gamepad_overlay_opacity = 55;
        cfg.gamepad_overlay_x = Some(700);
        cfg.gamepad_overlay_y = Some(400);
        cfg.gamepad_overlay_device = "xinput:0".to_owned();
        cfg.gamepad_overlay_body_opacity = 25;
        cfg.gamepad_overlay_stick_x = 180;
        cfg.gamepad_overlay_stick_y = 65;
        cfg.gamepad_overlay_body_color = "#112233".to_owned();
        cfg.gamepad_overlay_contour_color = "#445566".to_owned();
        cfg.gamepad_overlay_bumper_color = "#778899".to_owned();
        cfg.gamepad_overlay_trigger_color = "#aabbcc".to_owned();
        cfg.gamepad_overlay_stick_color = "#ddeeff".to_owned();
        cfg.gamepad_overlay_dpad_color = "#123456".to_owned();
        cfg.gamepad_overlay_face_x = "none".to_owned();
        cfg.gamepad_overlay_face_y = "#abcdef".to_owned();
        cfg.gamepad_overlay_face_b = "none".to_owned();
        cfg.gamepad_overlay_face_a = "#00ff88".to_owned();

        assert!(!cfg.gamepad_customization_is_default());
        assert!(cfg.reset_gamepad_customization());
        assert!(cfg.gamepad_customization_is_default());
        assert!(cfg.gamepad_overlay);
        assert_eq!(cfg.gamepad_overlay_scale, 1.4);
        assert_eq!(cfg.gamepad_overlay_opacity, 55);
        assert_eq!(cfg.gamepad_overlay_x, Some(700));
        assert_eq!(cfg.gamepad_overlay_y, Some(400));
        assert_eq!(cfg.gamepad_overlay_device, "xinput:0");
    }

    #[test]
    fn gamepad_customization_fields_normalize() {
        let mut cfg = Config::default();
        cfg.gamepad_overlay_body_opacity = 250;
        cfg.gamepad_overlay_stick_x = -10;
        cfg.gamepad_overlay_stick_y = 999;
        cfg.gamepad_overlay_body_color = " #ABC ".to_owned();
        cfg.gamepad_overlay_contour_color = "not-a-color".to_owned();
        cfg.gamepad_overlay_bumper_color = "#11223344".to_owned();
        cfg.gamepad_overlay_trigger_color = "   ".to_owned();
        cfg.gamepad_overlay_face_x = "  NONE ".to_owned();
        cfg.gamepad_overlay_face_y = "#F0A".to_owned();
        cfg.gamepad_overlay_face_b = "garbage".to_owned();
        cfg.gamepad_overlay_face_a = "#123456".to_owned();
        cfg.normalize();
        assert_eq!(cfg.gamepad_overlay_body_opacity, 100);
        assert_eq!(cfg.gamepad_overlay_stick_x, 0);
        assert_eq!(cfg.gamepad_overlay_stick_y, 200);
        assert_eq!(cfg.gamepad_overlay_body_color, "#aabbcc");
        assert_eq!(cfg.gamepad_overlay_contour_color, "");
        assert_eq!(cfg.gamepad_overlay_bumper_color, "#112233");
        assert_eq!(cfg.gamepad_overlay_trigger_color, "");
        assert_eq!(cfg.gamepad_overlay_face_x, "none");
        assert_eq!(cfg.gamepad_overlay_face_y, "#ff00aa");
        assert_eq!(cfg.gamepad_overlay_face_b, "");
        assert_eq!(cfg.gamepad_overlay_face_a, "#123456");
        cfg.gamepad_overlay_body_opacity = -5;
        cfg.gamepad_overlay_stick_x = 150;
        cfg.gamepad_overlay_stick_y = 50;
        cfg.normalize();
        assert_eq!(cfg.gamepad_overlay_body_opacity, 0);
        assert_eq!(cfg.gamepad_overlay_stick_x, 150);
        assert_eq!(cfg.gamepad_overlay_stick_y, 50);
    }
}
