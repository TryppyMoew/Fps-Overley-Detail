//! Live input monitoring for the Tools overlays.
//!
//! One stoppable background thread owns a message-only window. Raw Input
//! (RIDEV_INPUTSINK) delivers physical keyboard scan codes and HID reports even
//! when a game has focus; XInput slots 0-3 are polled for Xbox controllers.
//! Nothing here touches sensors, PresentMon or the OpenGL UI.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SPDRP_CLASS, SPDRP_DEVICEDESC,
    SPDRP_FRIENDLYNAME, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW,
};
use windows_sys::Win32::Foundation::{
    ERROR_SUCCESS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::XboxController::{
    BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW,
    BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_WIRED,
    XINPUT_BATTERY_INFORMATION, XINPUT_GAMEPAD, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B,
    XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT,
    XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER,
    XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB,
    XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
    XInputGetBatteryInformation, XInputGetState,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT, RIDEV_DEVNOTIFY,
    RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEHID, RIM_TYPEKEYBOARD,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GIDC_REMOVAL, GWLP_USERDATA,
    GetWindowLongPtrW, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, RI_KEY_BREAK, RI_KEY_E0,
    RI_KEY_E1, SetWindowLongPtrW, TranslateMessage, UnregisterClassW, WM_INPUT,
    WM_INPUT_DEVICE_CHANGE, WNDCLASSW,
};

/// How long a released key keeps showing its final hold time.
pub const HOLD_MS_RECENT: Duration = Duration::from_millis(1000);
const E0_FLAG: u16 = 0x0100;
const E1_FLAG: u16 = 0x0200;
const SCAN_INTERVAL: Duration = Duration::from_millis(1000);
const XINPUT_INTERVAL: Duration = Duration::from_millis(16);

// ---------------------------------------------------------------------------
// Public data model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadFamily {
    Xbox,
    PlayStation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadModel {
    Xbox,
    DualSense,
    DualSenseEdge,
    DualShock4,
}

impl GamepadModel {
    pub fn family(self) -> GamepadFamily {
        match self {
            Self::Xbox => GamepadFamily::Xbox,
            Self::DualSense | Self::DualSenseEdge | Self::DualShock4 => GamepadFamily::PlayStation,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Xbox => "xbox",
            Self::DualSense => "dualsense",
            Self::DualSenseEdge => "dualsense_edge",
            Self::DualShock4 => "dualshock4",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Xbox => "Xbox controller",
            Self::DualSense => "DualSense",
            Self::DualSenseEdge => "DualSense Edge",
            Self::DualShock4 => "DualShock 4",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "xbox" => Some(Self::Xbox),
            "dualsense" => Some(Self::DualSense),
            "dualsense_edge" => Some(Self::DualSenseEdge),
            "dualshock4" => Some(Self::DualShock4),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardDevice {
    /// Raw Input device path; stable identifier stored in config.
    pub id: String,
    pub label: String,
    pub is_virtual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamepadDevice {
    /// "xinput:0" or "hid:\\?\HID#..." (stable identifier stored in config).
    pub id: String,
    pub model: GamepadModel,
    pub name: String,
    /// "XInput 1", "HID" etc.
    pub detail: String,
    pub is_virtual: bool,
}

impl GamepadDevice {
    pub fn family(&self) -> GamepadFamily {
        self.model.family()
    }
}

/// Power source reported for a connected controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GamepadBattery {
    #[default]
    Unknown,
    /// Wired connection (XInput reports `BATTERY_TYPE_WIRED`).
    Wired,
    /// Wireless charge estimate in percent (XInput exposes four coarse levels).
    Percent(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct GamepadState {
    pub battery: GamepadBattery,
    pub south: bool, // Xbox A / PS Cross
    pub east: bool,  // Xbox B / PS Circle
    pub west: bool,  // Xbox X / PS Square
    pub north: bool, // Xbox Y / PS Triangle
    pub l1: bool,
    pub r1: bool,
    pub l2: bool,
    pub r2: bool,
    pub l3: bool,
    pub r3: bool,
    pub select: bool, // Xbox View / PS Create or Share
    pub start: bool,  // Xbox Menu / PS Options
    pub guide: bool,  // Xbox Guide / PS button
    pub share: bool,  // Xbox Share (not reported by XInput)
    pub mute: bool,   // DualSense mute
    pub touchpad: bool,
    pub dpad_up: bool,
    pub dpad_down: bool,
    pub dpad_left: bool,
    pub dpad_right: bool,
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub left_trigger: f32,
    pub right_trigger: f32,
}

impl GamepadState {
    pub fn any_pressed(&self) -> bool {
        self.south
            || self.east
            || self.west
            || self.north
            || self.l1
            || self.r1
            || self.l2
            || self.r2
            || self.l3
            || self.r3
            || self.select
            || self.start
            || self.guide
            || self.share
            || self.mute
            || self.touchpad
            || self.dpad_up
            || self.dpad_down
            || self.dpad_left
            || self.dpad_right
            || self.left_stick != (0.0, 0.0)
            || self.right_stick != (0.0, 0.0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MonitorSnapshot {
    pub keyboards: Vec<KeyboardDevice>,
    pub gamepads: Vec<GamepadDevice>,
    pub gamepad_states: HashMap<String, GamepadState>,
    /// Canonical scan code -> press instant.
    pub keys_down: HashMap<u16, Instant>,
    /// Canonical scan code -> (hold ms, time when the value is no longer shown).
    pub keys_recent: HashMap<u16, (u32, Instant)>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedGamepad<'a> {
    pub model: GamepadModel,
    pub device: Option<&'a GamepadDevice>,
    pub state: Option<&'a GamepadState>,
}

impl MonitorSnapshot {
    pub fn held_ms(&self, key: u16, now: Instant) -> Option<u32> {
        self.keys_down.get(&key).map(|start| {
            now.saturating_duration_since(*start)
                .as_millis()
                .min(999_999) as u32
        })
    }

    pub fn recent_ms(&self, key: u16, now: Instant) -> Option<u32> {
        self.keys_recent.get(&key).and_then(
            |(ms, until)| {
                if *until > now { Some(*ms) } else { None }
            },
        )
    }

    /// First connected controller that is not a virtual pad.
    pub fn auto_gamepad(&self) -> Option<&GamepadDevice> {
        self.gamepads.iter().find(|device| !device.is_virtual)
    }

    /// Resolves the configured selection. Empty = auto (physical controllers
    /// only). A missing explicit selection keeps its family for the UI label
    /// while the overlay itself shows only a waiting note.
    pub fn resolve_gamepad(&self, selected: &str) -> ResolvedGamepad<'_> {
        if selected.trim().is_empty() {
            return match self.auto_gamepad() {
                Some(device) => ResolvedGamepad {
                    model: device.model,
                    device: Some(device),
                    state: self.gamepad_states.get(&device.id),
                },
                None => ResolvedGamepad {
                    model: GamepadModel::Xbox,
                    device: None,
                    state: None,
                },
            };
        }
        match self.gamepads.iter().find(|device| device.id == selected) {
            Some(device) => ResolvedGamepad {
                model: device.model,
                device: Some(device),
                state: self.gamepad_states.get(&device.id),
            },
            None => ResolvedGamepad {
                model: model_from_device_id(selected).unwrap_or(GamepadModel::Xbox),
                device: None,
                state: None,
            },
        }
    }
}

pub fn model_from_device_id(id: &str) -> Option<GamepadModel> {
    if id.starts_with("xinput:") {
        return Some(GamepadModel::Xbox);
    }
    let upper = id.to_ascii_uppercase();
    let (vid, pid) = parse_vid_pid(&upper)?;
    ps_model_from_ids(vid, pid)
}

// ---------------------------------------------------------------------------
// Pure parsing helpers (covered by unit tests)
// ---------------------------------------------------------------------------

/// Canonical key id from a Raw Input keyboard event: low byte = scan code,
/// bit 8 = E0 extended, bit 9 = E1 (Pause). Any E1 sequence is normalised to
/// the Pause key.
pub fn canonical_scan_code(make_code: u16, flags: u16) -> u16 {
    let e0 = (RI_KEY_E0 as u16) & flags != 0;
    let e1 = (RI_KEY_E1 as u16) & flags != 0;
    if e1 {
        return E1_FLAG | 0x45;
    }
    let mut code = make_code & 0x00ff;
    if e0 {
        code |= E0_FLAG;
    }
    code
}

/// Applies one MAKE/BREAK event to the hold-time maps. Repeated MAKE events
/// (key auto-repeat) are ignored so timing starts at the first press only.
/// Returns true when the visible state changed.
pub fn record_keyboard_event(
    keys_down: &mut HashMap<u16, Instant>,
    keys_recent: &mut HashMap<u16, (u32, Instant)>,
    key: u16,
    is_break: bool,
    now: Instant,
) -> bool {
    if is_break {
        let Some(start) = keys_down.remove(&key) else {
            return false;
        };
        let ms = now
            .saturating_duration_since(start)
            .as_millis()
            .min(999_999) as u32;
        keys_recent.insert(key, (ms, now + HOLD_MS_RECENT));
        true
    } else {
        if keys_down.contains_key(&key) {
            return false;
        }
        keys_down.insert(key, now);
        keys_recent.remove(&key);
        true
    }
}

/// Replaces synthetic key repeats with "key still down" for a short grace
/// period. Used when a raw keyboard device disappears while keys are held.
pub fn release_all_keys(
    keys_down: &mut HashMap<u16, Instant>,
    keys_recent: &mut HashMap<u16, (u32, Instant)>,
    now: Instant,
) -> bool {
    if keys_down.is_empty() {
        return false;
    }
    let drained: Vec<(u16, Instant)> = keys_down.drain().collect();
    for (key, start) in drained {
        let ms = now
            .saturating_duration_since(start)
            .as_millis()
            .min(999_999) as u32;
        keys_recent.insert(key, (ms, now + HOLD_MS_RECENT));
    }
    true
}

fn normalize_stick(x: f32, y: f32) -> (f32, f32) {
    let mut nx = x.clamp(-1.0, 1.0);
    let mut ny = y.clamp(-1.0, 1.0);
    let len = (nx * nx + ny * ny).sqrt();
    const DEADZONE: f32 = 0.08;
    if len <= DEADZONE {
        return (0.0, 0.0);
    }
    if len > 1.0 {
        nx /= len;
        ny /= len;
    }
    let scaled = ((len - DEADZONE) / (1.0 - DEADZONE)).min(1.0);
    let factor = scaled / len.max(0.0001);
    (nx * factor, ny * factor)
}

fn normalize_stick_byte(x: u8, y: u8) -> (f32, f32) {
    // HID sticks report the up direction as smaller byte values; the public
    // state convention is x right-positive, y up-positive.
    normalize_stick((x as f32 - 128.0) / 127.5, (128.0 - y as f32) / 127.5)
}

fn trigger_pair(analog: u8, digital: bool) -> (f32, bool) {
    let mut level = (analog as f32 / 255.0).clamp(0.0, 1.0);
    if digital && level < 0.05 {
        level = 1.0;
    }
    (level, level > 0.04)
}

fn xinput_trigger(value: u8) -> (f32, bool) {
    let level = value as f32 / 255.0;
    (level, level > 0.04)
}

pub fn gamepad_from_xinput(g: &XINPUT_GAMEPAD) -> GamepadState {
    let b = g.wButtons;
    let (lx, ly) = normalize_stick(g.sThumbLX as f32 / 32767.0, g.sThumbLY as f32 / 32767.0);
    let (rx, ry) = normalize_stick(g.sThumbRX as f32 / 32767.0, g.sThumbRY as f32 / 32767.0);
    let (lt, l2) = xinput_trigger(g.bLeftTrigger);
    let (rt, r2) = xinput_trigger(g.bRightTrigger);
    GamepadState {
        battery: GamepadBattery::Unknown,
        south: b & XINPUT_GAMEPAD_A != 0,
        east: b & XINPUT_GAMEPAD_B != 0,
        west: b & XINPUT_GAMEPAD_X != 0,
        north: b & XINPUT_GAMEPAD_Y != 0,
        l1: b & XINPUT_GAMEPAD_LEFT_SHOULDER != 0,
        r1: b & XINPUT_GAMEPAD_RIGHT_SHOULDER != 0,
        l2,
        r2,
        l3: b & XINPUT_GAMEPAD_LEFT_THUMB != 0,
        r3: b & XINPUT_GAMEPAD_RIGHT_THUMB != 0,
        select: b & XINPUT_GAMEPAD_BACK != 0,
        start: b & XINPUT_GAMEPAD_START != 0,
        // XInput has no Guide / Share bits.
        guide: false,
        share: false,
        mute: false,
        touchpad: false,
        dpad_up: b & XINPUT_GAMEPAD_DPAD_UP != 0,
        dpad_down: b & XINPUT_GAMEPAD_DPAD_DOWN != 0,
        dpad_left: b & XINPUT_GAMEPAD_DPAD_LEFT != 0,
        dpad_right: b & XINPUT_GAMEPAD_DPAD_RIGHT != 0,
        left_stick: (lx, ly),
        right_stick: (rx, ry),
        left_trigger: lt,
        right_trigger: rt,
    }
}

fn ps_state_from_parts(
    model: GamepadModel,
    axes: [u8; 4],
    buttons: [u8; 3],
    trigger_left: u8,
    trigger_right: u8,
) -> GamepadState {
    let (lx, ly) = normalize_stick_byte(axes[0], axes[1]);
    let (rx, ry) = normalize_stick_byte(axes[2], axes[3]);
    let hat = buttons[0] & 0x0f;
    let (dpad_up, dpad_right, dpad_down, dpad_left) = match hat {
        0 => (true, false, false, false),
        1 => (true, true, false, false),
        2 => (false, true, false, false),
        3 => (false, true, true, false),
        4 => (false, false, true, false),
        5 => (false, false, true, true),
        6 => (false, false, false, true),
        7 => (true, false, false, true),
        _ => (false, false, false, false),
    };
    let (lt, l2) = trigger_pair(trigger_left, buttons[1] & 0x04 != 0);
    let (rt, r2) = trigger_pair(trigger_right, buttons[1] & 0x08 != 0);
    let has_mute = matches!(model, GamepadModel::DualSense | GamepadModel::DualSenseEdge);
    GamepadState {
        battery: GamepadBattery::Unknown,
        west: buttons[0] & 0x10 != 0,  // Square
        south: buttons[0] & 0x20 != 0, // Cross
        east: buttons[0] & 0x40 != 0,  // Circle
        north: buttons[0] & 0x80 != 0, // Triangle
        l1: buttons[1] & 0x01 != 0,
        r1: buttons[1] & 0x02 != 0,
        l2,
        r2,
        select: buttons[1] & 0x10 != 0,
        start: buttons[1] & 0x20 != 0,
        l3: buttons[1] & 0x40 != 0,
        r3: buttons[1] & 0x80 != 0,
        guide: buttons[2] & 0x01 != 0,
        touchpad: buttons[2] & 0x02 != 0,
        mute: has_mute && buttons[2] & 0x04 != 0,
        share: false,
        dpad_up,
        dpad_right,
        dpad_down,
        dpad_left,
        left_stick: (lx, ly),
        right_stick: (rx, ry),
        left_trigger: lt,
        right_trigger: rt,
    }
}

fn parse_dualsense_report(data: &[u8]) -> Option<GamepadState> {
    let id = *data.first()?;
    match id {
        0x01 => {
            let rest = data.get(1..)?;
            // Simple 10-byte state report (also padded to 78 bytes on some links).
            if data.len() == 10 || data.len() == 78 {
                if rest.len() < 9 {
                    return None;
                }
                return Some(ps_state_from_parts(
                    GamepadModel::DualSense,
                    [rest[0], rest[1], rest[2], rest[3]],
                    [rest[4], rest[5], rest[6]],
                    rest[7],
                    rest[8],
                ));
            }
            // Extended USB report: axes(4), L2, R2, counter, buttons[4]...
            if rest.len() < 10 {
                return None;
            }
            Some(ps_state_from_parts(
                GamepadModel::DualSense,
                [rest[0], rest[1], rest[2], rest[3]],
                [rest[7], rest[8], rest[9]],
                rest[4],
                rest[5],
            ))
        }
        0x31 => {
            // Bluetooth extended report: [id, seq, state...]
            let rest = data.get(2..)?;
            if rest.len() < 10 {
                return None;
            }
            Some(ps_state_from_parts(
                GamepadModel::DualSense,
                [rest[0], rest[1], rest[2], rest[3]],
                [rest[7], rest[8], rest[9]],
                rest[4],
                rest[5],
            ))
        }
        _ => None,
    }
}

fn parse_dualshock4_report(data: &[u8]) -> Option<GamepadState> {
    let id = *data.first()?;
    let rest = match id {
        0x01 => data.get(1..)?,
        0x11..=0x19 => data.get(3..)?, // BT extended: [id, ?, ?, state...]
        _ => return None,
    };
    if rest.len() < 9 {
        return None;
    }
    Some(ps_state_from_parts(
        GamepadModel::DualShock4,
        [rest[0], rest[1], rest[2], rest[3]],
        [rest[4], rest[5], rest[6]],
        rest[7],
        rest[8],
    ))
}

pub fn parse_ps_report(model: GamepadModel, data: &[u8]) -> Option<GamepadState> {
    match model {
        GamepadModel::DualSense | GamepadModel::DualSenseEdge => parse_dualsense_report(data),
        GamepadModel::DualShock4 => parse_dualshock4_report(data),
        GamepadModel::Xbox => None,
    }
}

/// PlayStation controllers supported through Raw HID.
fn ps_model_from_ids(vid: u16, pid: u16) -> Option<GamepadModel> {
    if vid != 0x054c {
        return None;
    }
    match pid {
        0x0ce6 => Some(GamepadModel::DualSense),
        0x0df2 => Some(GamepadModel::DualSenseEdge),
        0x05c4 | 0x09cc | 0x09cd => Some(GamepadModel::DualShock4),
        _ => None,
    }
}

fn find_hex_after(text: &str, tag: &str) -> Option<u16> {
    let index = text.find(tag)?;
    let rest = &text[index + tag.len()..];
    let digits = rest.get(..4)?;
    u16::from_str_radix(digits, 16).ok()
}

fn parse_vid_pid(path_upper: &str) -> Option<(u16, u16)> {
    Some((
        find_hex_after(path_upper, "VID_")?,
        find_hex_after(path_upper, "PID_")?,
    ))
}

fn is_virtual_path(path: &str) -> bool {
    let upper = path.to_ascii_uppercase();
    upper.contains("ROOT#")
        || upper.contains("VIRTUAL")
        || upper.contains("VIGEM")
        || upper.contains("GENITECH")
        || upper.contains("VOYJOY")
        || upper.contains("FEIZHI")
}

fn is_virtual_instance(instance_upper: &str) -> bool {
    instance_upper.starts_with("ROOT\\")
        || instance_upper.starts_with("SWD\\")
        || instance_upper.contains("VIRTUAL")
        || instance_upper.contains("VIGEM")
        || instance_upper.contains("GENITECH")
        || instance_upper.contains("VOYJOY")
}

// ---------------------------------------------------------------------------
// Device enumeration
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct PnpDevice {
    class: String,
    name: String,
    instance: String,
}

impl PnpDevice {
    fn is_virtual(&self) -> bool {
        is_virtual_instance(&self.instance.to_ascii_uppercase())
            || self.name.to_lowercase().contains("virtual")
    }
}

fn utf16_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn read_registry_property(set: HDEVINFO, data: &SP_DEVINFO_DATA, property: u32) -> Option<String> {
    let mut buf = vec![0u8; 4096];
    let mut size = 0u32;
    let mut kind = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            set,
            data,
            property,
            &mut kind,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut size,
        )
    };
    if ok == 0 || size < 2 {
        return None;
    }
    let chars = (size as usize / 2).min(buf.len() / 2);
    let units = unsafe { slice::from_raw_parts(buf.as_ptr() as *const u16, chars) };
    let text = utf16_string(units);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn enumerate_pnp_devices() -> Vec<PnpDevice> {
    let mut result = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        );
        if set == INVALID_HANDLE_VALUE as HDEVINFO || set == 0 {
            return result;
        }
        let mut index = 0u32;
        loop {
            let mut data: SP_DEVINFO_DATA = zeroed();
            data.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, index, &mut data) == 0 {
                break;
            }
            index += 1;
            let class = read_registry_property(set, &data, SPDRP_CLASS).unwrap_or_default();
            let name = read_registry_property(set, &data, SPDRP_FRIENDLYNAME)
                .or_else(|| read_registry_property(set, &data, SPDRP_DEVICEDESC))
                .unwrap_or_default();
            let mut id_buf = [0u16; 512];
            let mut required = 0u32;
            let ok = SetupDiGetDeviceInstanceIdW(
                set,
                &data,
                id_buf.as_mut_ptr(),
                id_buf.len() as u32,
                &mut required,
            );
            let instance = if ok != 0 {
                utf16_string(&id_buf)
            } else {
                String::new()
            };
            if !name.is_empty() {
                result.push(PnpDevice {
                    class,
                    name,
                    instance,
                });
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    result
}

/// Splits present PnP devices into (Xbox controllers, virtual gamepads).
/// Both lists provide display names and virtual markers for XInput slots.
fn classify_xbox_pnp(devices: &[PnpDevice]) -> (Vec<PnpDevice>, Vec<PnpDevice>) {
    let mut real = Vec::new();
    let mut virtual_pads = Vec::new();
    for device in devices {
        let class = device.class.to_ascii_lowercase();
        let name = device.name.to_lowercase();
        let instance = device.instance.to_ascii_uppercase();
        let virtual_device = device.is_virtual();
        if virtual_device {
            let mentions_pad = name.contains("gamepad")
                || name.contains("controller")
                || name.contains("xbox")
                || name.contains("xinput")
                || instance.contains("GAMEPAD")
                || instance.contains("XINPUT")
                || instance.contains("JOYSTICK");
            if mentions_pad {
                virtual_pads.push(device.clone());
            }
            continue;
        }
        let xbox_class =
            class.contains("xna") || class.contains("xbox") || class.contains("xinput");
        let is_xbox = xbox_class
            || (instance.contains("VID_045E")
                && (name.contains("controller")
                    || name.contains("gamepad")
                    || name.contains("xbox")));
        if is_xbox {
            real.push(device.clone());
        }
    }
    (real, virtual_pads)
}

fn get_device_name(handle: HANDLE) -> Option<String> {
    let mut size = 0u32;
    let first =
        unsafe { GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, ptr::null_mut(), &mut size) };
    if first == u32::MAX || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; size as usize + 1];
    let mut size2 = (buf.len() * size_of::<u16>()) as u32;
    let got = unsafe {
        GetRawInputDeviceInfoW(
            handle,
            RIDI_DEVICENAME,
            buf.as_mut_ptr() as *mut c_void,
            &mut size2,
        )
    };
    if got == u32::MAX || got == 0 {
        return None;
    }
    // RIDI_DEVICENAME reports the character count (including the terminator).
    let chars = (got as usize).min(buf.len());
    let text = utf16_string(&buf[..chars]);
    if text.is_empty() { None } else { Some(text) }
}

#[derive(Clone, Copy, Debug)]
struct HidUsageInfo {
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
}

fn get_hid_info(handle: HANDLE) -> Option<HidUsageInfo> {
    let mut info: RID_DEVICE_INFO = unsafe { zeroed() };
    info.cbSize = size_of::<RID_DEVICE_INFO>() as u32;
    let mut size = size_of::<RID_DEVICE_INFO>() as u32;
    let got = unsafe {
        GetRawInputDeviceInfoW(
            handle,
            RIDI_DEVICEINFO,
            &mut info as *mut RID_DEVICE_INFO as *mut c_void,
            &mut size,
        )
    };
    if got == u32::MAX || info.dwType != RIM_TYPEHID {
        return None;
    }
    let hid = unsafe { info.Anonymous.hid };
    Some(HidUsageInfo {
        vid: (hid.dwVendorId & 0xffff) as u16,
        pid: (hid.dwProductId & 0xffff) as u16,
        usage_page: hid.usUsagePage,
        usage: hid.usUsage,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PsHidDevice {
    id: String,
    model: GamepadModel,
    name: String,
    detail: String,
    is_virtual: bool,
}

impl PsHidDevice {
    fn as_gamepad(&self) -> GamepadDevice {
        GamepadDevice {
            id: self.id.clone(),
            model: self.model,
            name: self.name.clone(),
            detail: self.detail.clone(),
            is_virtual: self.is_virtual,
        }
    }
}

struct RawScan {
    keyboards: Vec<KeyboardDevice>,
    keyboard_handles: HashMap<usize, String>,
    ps_by_handle: HashMap<usize, PsHidDevice>,
}

fn keyboard_base_label(path: &str) -> String {
    let upper = path.to_ascii_uppercase();
    if let Some((vid, pid)) = parse_vid_pid(&upper) {
        format!("Keyboard · VID_{vid:04X}:PID_{pid:04X}")
    } else if upper.contains("ACPI#") {
        "PS/2 keyboard".to_owned()
    } else if upper.contains("ROOT#") || upper.contains("VIRTUAL") {
        let detail = path
            .split('#')
            .nth(1)
            .unwrap_or("")
            .replace('_', " ")
            .to_lowercase();
        if detail.is_empty() {
            "Virtual keyboard".to_owned()
        } else {
            format!("Virtual keyboard · {detail}")
        }
    } else {
        "Keyboard".to_owned()
    }
}

fn enumerate_raw_devices() -> RawScan {
    let mut raw_handles: Vec<(HANDLE, u32)> = Vec::new();
    unsafe {
        let mut count = 0u32;
        let header = size_of::<RAWINPUTDEVICELIST>() as u32;
        let first = GetRawInputDeviceList(ptr::null_mut(), &mut count, header);
        if first == u32::MAX || count == 0 {
            return RawScan {
                keyboards: Vec::new(),
                keyboard_handles: HashMap::new(),
                ps_by_handle: HashMap::new(),
            };
        }
        let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let got = GetRawInputDeviceList(list.as_mut_ptr(), &mut count, header);
        if got == u32::MAX {
            return RawScan {
                keyboards: Vec::new(),
                keyboard_handles: HashMap::new(),
                ps_by_handle: HashMap::new(),
            };
        }
        for item in list.into_iter().take(got as usize) {
            raw_handles.push((item.hDevice, item.dwType));
        }
    }

    let mut keyboards: Vec<KeyboardDevice> = Vec::new();
    let mut keyboard_handles: HashMap<usize, String> = HashMap::new();
    let mut ps_by_handle: HashMap<usize, PsHidDevice> = HashMap::new();
    for (handle, kind) in raw_handles {
        if kind == RIM_TYPEKEYBOARD {
            let Some(path) = get_device_name(handle) else {
                continue;
            };
            let is_virtual = is_virtual_path(&path);
            let mut label = keyboard_base_label(&path);
            if is_virtual && !label.starts_with("Virtual") {
                label = format!("Virtual · {label}");
            }
            keyboard_handles.insert(handle as usize, path.clone());
            keyboards.push(KeyboardDevice {
                id: path,
                label,
                is_virtual,
            });
        } else if kind == RIM_TYPEHID {
            let Some(name) = get_device_name(handle) else {
                continue;
            };
            let upper = name.to_ascii_uppercase();
            let info = get_hid_info(handle);
            let (vid, pid) = match info {
                Some(info) => (info.vid, info.pid),
                None => match parse_vid_pid(&upper) {
                    Some(ids) => ids,
                    None => continue,
                },
            };
            let Some(model) = ps_model_from_ids(vid, pid) else {
                continue;
            };
            if let Some(info) = info {
                let is_pad_usage =
                    info.usage_page == 0x0001 && (info.usage == 0x0005 || info.usage == 0x0004);
                if !is_pad_usage {
                    continue;
                }
            }
            let is_virtual = is_virtual_path(&name);
            let id = format!("hid:{name}");
            ps_by_handle.insert(
                handle as usize,
                PsHidDevice {
                    id,
                    model,
                    name: model.title().to_owned(),
                    detail: "HID".to_owned(),
                    is_virtual,
                },
            );
        }
    }

    // Make duplicate keyboard labels distinguishable in the selector.
    let mut counts: HashMap<String, u32> = HashMap::new();
    for keyboard in &mut keyboards {
        let count = counts.entry(keyboard.label.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            keyboard.label = format!("{} #{}", keyboard.label, *count);
        }
    }

    RawScan {
        keyboards,
        keyboard_handles,
        ps_by_handle,
    }
}

// ---------------------------------------------------------------------------
// Shared monitor state and background thread
// ---------------------------------------------------------------------------

struct Shared {
    keyboards: Vec<KeyboardDevice>,
    /// Raw Input device handle -> device path, refreshed by the periodic scan.
    keyboard_handles: HashMap<usize, String>,
    selected_keyboard: String,
    ps_by_handle: HashMap<usize, PsHidDevice>,
    ps_gamepads: Vec<GamepadDevice>,
    xinput_gamepads: Vec<GamepadDevice>,
    gamepads: Vec<GamepadDevice>,
    gamepad_states: HashMap<String, GamepadState>,
    keys_down: HashMap<u16, Instant>,
    keys_recent: HashMap<u16, (u32, Instant)>,
    error: Option<String>,
}

impl Shared {
    fn new() -> Self {
        Self {
            keyboards: Vec::new(),
            keyboard_handles: HashMap::new(),
            selected_keyboard: String::new(),
            ps_by_handle: HashMap::new(),
            ps_gamepads: Vec::new(),
            xinput_gamepads: Vec::new(),
            gamepads: Vec::new(),
            gamepad_states: HashMap::new(),
            keys_down: HashMap::new(),
            keys_recent: HashMap::new(),
            error: None,
        }
    }

    fn keyboard_accepted_for_handle(&self, handle: usize) -> bool {
        // Synthetic input (SendInput, on-screen keyboard, remote sessions) is
        // delivered with a null device handle; no filter can attribute it, so
        // let it drive the overlay instead of silently dropping every key.
        if handle == 0 {
            return true;
        }
        let Some(path) = self.keyboard_handles.get(&handle) else {
            return false;
        };
        keyboard_accepted(&self.keyboards, &self.selected_keyboard, path)
    }
}

fn keyboard_accepted(keyboards: &[KeyboardDevice], selected: &str, handle_path: &str) -> bool {
    let Some(device) = keyboards.iter().find(|device| device.id == handle_path) else {
        return false;
    };
    if selected.is_empty() {
        !device.is_virtual
    } else {
        device.id == selected
    }
}

fn rebuild_gamepads(shared: &mut Shared) {
    let mut list = shared.xinput_gamepads.clone();
    let mut ps_list: Vec<GamepadDevice> = shared
        .ps_by_handle
        .values()
        .map(|p| p.as_gamepad())
        .collect();
    ps_list.sort_by(|a, b| a.id.cmp(&b.id));
    list.extend(ps_list);
    // Virtual pads are listed after physical ones so "Auto" naturally prefers
    // real controllers; explicit selection still works for any id.
    list.sort_by_key(|device| device.is_virtual);
    shared.gamepads = list;
}

fn apply_scan(shared: &Arc<Mutex<Shared>>, scan: RawScan, wake: &Arc<dyn Fn() + Send + Sync>) {
    let mut changed = false;
    {
        let Ok(mut guard) = shared.lock() else {
            return;
        };
        let sh = &mut *guard;
        let keyboards_changed =
            sh.keyboards != scan.keyboards || sh.keyboard_handles != scan.keyboard_handles;
        if keyboards_changed {
            sh.keyboards = scan.keyboards;
            sh.keyboard_handles = scan.keyboard_handles;
            // Releases on a vanished or reconfigured keyboard finish their hold
            // timers instead of leaving keys stuck down.
            let _ = release_all_keys(&mut sh.keys_down, &mut sh.keys_recent, Instant::now());
            changed = true;
        }
        let new_ids: HashSet<String> = scan.ps_by_handle.values().map(|p| p.id.clone()).collect();
        sh.ps_gamepads = scan.ps_by_handle.values().map(|p| p.as_gamepad()).collect();
        sh.ps_gamepads.sort_by(|a, b| a.id.cmp(&b.id));
        sh.gamepad_states
            .retain(|id, _| !id.starts_with("hid:") || new_ids.contains(id));
        let ps_changed = sh.ps_by_handle.len() != scan.ps_by_handle.len()
            || sh
                .ps_by_handle
                .iter()
                .any(|(handle, old)| scan.ps_by_handle.get(handle) != Some(old));
        sh.ps_by_handle = scan.ps_by_handle;
        if ps_changed {
            changed = true;
        }
        let before: Vec<GamepadDevice> = sh.gamepads.clone();
        let before_states = sh.gamepad_states.len();
        rebuild_gamepads(sh);
        if sh.gamepads != before || sh.gamepad_states.len() != before_states {
            changed = true;
        }
    }
    if changed {
        wake();
    }
}

fn xinput_slot_identity(
    index: usize,
    real_names: &[String],
    virtual_names: &[String],
) -> (String, bool) {
    if let Some(name) = real_names.get(index) {
        return (name.clone(), false);
    }
    if !virtual_names.is_empty() {
        let name = &virtual_names[(index - real_names.len()) % virtual_names.len()];
        return (format!("{name} (virtual)"), true);
    }
    ("Xbox controller".to_owned(), false)
}

/// Maps the raw XInput battery fields to the overlay power state.
/// XInput only distinguishes four charge levels, so wireless percentages are
/// coarse: Empty 0%, Low 33%, Medium 66%, Full 100%.
pub fn battery_from_xinput_info(battery_type: u8, battery_level: u8) -> GamepadBattery {
    match battery_type {
        BATTERY_TYPE_WIRED => GamepadBattery::Wired,
        BATTERY_TYPE_DISCONNECTED => GamepadBattery::Unknown,
        _ => {
            let percent = match battery_level {
                BATTERY_LEVEL_EMPTY => 0,
                BATTERY_LEVEL_LOW => 33,
                BATTERY_LEVEL_MEDIUM => 66,
                BATTERY_LEVEL_FULL => 100,
                _ => return GamepadBattery::Unknown,
            };
            GamepadBattery::Percent(percent)
        }
    }
}

fn xinput_battery(slot: u32) -> GamepadBattery {
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    let rc = unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
    if rc != ERROR_SUCCESS {
        return GamepadBattery::Unknown;
    }
    battery_from_xinput_info(info.BatteryType, info.BatteryLevel)
}

fn poll_xinput(
    shared: &Arc<Mutex<Shared>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    real_names: &[String],
    virtual_names: &[String],
) {
    let mut connected: Vec<(u32, GamepadState)> = Vec::new();
    for slot in 0..4u32 {
        let mut state: XINPUT_STATE = unsafe { zeroed() };
        let rc = unsafe { XInputGetState(slot, &mut state) };
        if rc == ERROR_SUCCESS {
            let mut pad = gamepad_from_xinput(&state.Gamepad);
            pad.battery = xinput_battery(slot);
            connected.push((slot, pad));
        }
    }
    let mut xinput_gamepads = Vec::new();
    let mut fresh_states: HashMap<String, GamepadState> = HashMap::new();
    for (index, (slot, state)) in connected.into_iter().enumerate() {
        let (name, is_virtual) = xinput_slot_identity(index, real_names, virtual_names);
        let id = format!("xinput:{slot}");
        xinput_gamepads.push(GamepadDevice {
            id: id.clone(),
            model: GamepadModel::Xbox,
            name,
            detail: format!("XInput {}", slot + 1),
            is_virtual,
        });
        fresh_states.insert(id, state);
    }
    let mut changed = false;
    {
        let Ok(mut sh) = shared.lock() else {
            return;
        };
        let old_ids: Vec<String> = sh
            .gamepad_states
            .keys()
            .filter(|id| id.starts_with("xinput:"))
            .cloned()
            .collect();
        for id in old_ids {
            if !fresh_states.contains_key(&id) {
                sh.gamepad_states.remove(&id);
                changed = true;
            }
        }
        for (id, state) in fresh_states {
            if sh.gamepad_states.get(&id) != Some(&state) {
                sh.gamepad_states.insert(id, state);
                changed = true;
            }
        }
        if sh.xinput_gamepads != xinput_gamepads {
            sh.xinput_gamepads = xinput_gamepads;
            let before = sh.gamepads.clone();
            rebuild_gamepads(&mut sh);
            if sh.gamepads != before {
                changed = true;
            }
        }
    }
    if changed {
        wake();
    }
}

struct WndState {
    shared: Arc<Mutex<Shared>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    rescan: AtomicBool,
}

fn handle_device_removal(state: &WndState, handle: HANDLE) {
    let mut changed = false;
    if let Ok(mut guard) = state.shared.lock() {
        let sh = &mut *guard;
        let key = handle as usize;
        if sh.keyboard_handles.remove(&key).is_some() {
            let _ = release_all_keys(&mut sh.keys_down, &mut sh.keys_recent, Instant::now());
            changed = true;
        }
        if let Some(ps) = sh.ps_by_handle.remove(&key) {
            sh.ps_gamepads.retain(|device| device.id != ps.id);
            sh.gamepad_states.remove(&ps.id);
            let before = sh.gamepads.clone();
            rebuild_gamepads(sh);
            if before != sh.gamepads {
                changed = true;
            }
        }
    }
    state.rescan.store(true, Ordering::Relaxed);
    if changed {
        (state.wake)();
    }
}

unsafe fn handle_raw_input(state: &WndState, lparam: LPARAM) {
    let hraw = lparam as *mut c_void as windows_sys::Win32::UI::Input::HRAWINPUT;
    let header_size = size_of::<RAWINPUTHEADER>() as u32;
    let mut size = 0u32;
    let got = unsafe { GetRawInputData(hraw, RID_INPUT, ptr::null_mut(), &mut size, header_size) };
    if got == u32::MAX || size == 0 {
        return;
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let mut size2 = size;
    let got = unsafe {
        GetRawInputData(
            hraw,
            RID_INPUT,
            buf.as_mut_ptr() as *mut c_void,
            &mut size2,
            header_size,
        )
    };
    if got == u32::MAX || got == 0 {
        return;
    }
    let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
    match raw.header.dwType {
        RIM_TYPEKEYBOARD => {
            let kb = unsafe { raw.data.keyboard };
            let handle = raw.header.hDevice;
            let code = canonical_scan_code(kb.MakeCode, kb.Flags);
            let is_break = (kb.Flags & RI_KEY_BREAK as u16) != 0;
            let now = Instant::now();
            let mut changed = false;
            {
                let Ok(mut guard) = state.shared.lock() else {
                    return;
                };
                let sh = &mut *guard;
                if !sh.keyboard_accepted_for_handle(handle as usize) {
                    return;
                }
                if record_keyboard_event(
                    &mut sh.keys_down,
                    &mut sh.keys_recent,
                    code,
                    is_break,
                    now,
                ) {
                    changed = true;
                }
            }
            if changed {
                (state.wake)();
            }
        }
        RIM_TYPEHID => {
            let (handle, report_size, count, total) = {
                let hid = unsafe { &raw.data.hid };
                (
                    raw.header.hDevice as usize,
                    hid.dwSizeHid as usize,
                    hid.dwCount as usize,
                    hid.dwSizeHid as usize * hid.dwCount as usize,
                )
            };
            if report_size == 0 || total == 0 {
                return;
            }
            let hid_ptr = ptr::addr_of!(raw.data.hid) as *const u8;
            let available = (buf.len() * 8).min(got as usize);
            if header_size as usize + 8 + total > available {
                return;
            }
            // RAWHID is { dwSizeHid: u32, dwCount: u32, bRawData: [u8; 1] }.
            let data_ptr = unsafe { hid_ptr.add(8) };
            let data = unsafe { slice::from_raw_parts(data_ptr, total) };
            let mut changed = false;
            {
                let Ok(mut sh) = state.shared.lock() else {
                    return;
                };
                let Some(info) = sh.ps_by_handle.get(&handle).cloned() else {
                    return;
                };
                for report in data.chunks_exact(report_size).take(count) {
                    if let Some(parsed) = parse_ps_report(info.model, report) {
                        let previous = sh.gamepad_states.get(&info.id);
                        if previous != Some(&parsed) {
                            sh.gamepad_states.insert(info.id.clone(), parsed);
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                (state.wake)();
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn monitor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WndState;
            if !ptr.is_null() {
                unsafe { handle_raw_input(&*ptr, lparam) };
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_INPUT_DEVICE_CHANGE => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WndState;
            if !ptr.is_null() {
                if wparam == GIDC_REMOVAL as usize {
                    handle_device_removal(unsafe { &*ptr }, lparam as HANDLE);
                } else {
                    unsafe { (&*ptr).rescan.store(true, Ordering::Relaxed) };
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn run_monitor(
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    unsafe {
        let hinstance = GetModuleHandleW(ptr::null());
        if hinstance.is_null() {
            if let Ok(mut sh) = shared.lock() {
                sh.error = Some("GetModuleHandleW failed".to_owned());
            }
            return;
        }
        let class_name: Vec<u16> = "FodToolsInputMonitor\0".encode_utf16().collect();
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(monitor_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // Ignore ERROR_CLASS_ALREADY_EXISTS when a previous monitor stopped.
        let _ = windows_sys::Win32::UI::WindowsAndMessaging::RegisterClassW(&wc);

        let state = Box::new(WndState {
            shared: Arc::clone(&shared),
            wake: Arc::clone(&wake),
            rescan: AtomicBool::new(false),
        });
        let state_ptr = Box::into_raw(state);
        let title: Vec<u16> = "FOD Tools Input\0".encode_utf16().collect();
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            let err = GetLastError();
            drop(Box::from_raw(state_ptr));
            if let Ok(mut sh) = shared.lock() {
                sh.error = Some(format!("CreateWindowExW failed ({err})"));
            }
            return;
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        let register = |flags: u32| -> bool {
            let devices = [
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x06,
                    dwFlags: flags,
                    hwndTarget: hwnd,
                },
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x05,
                    dwFlags: flags,
                    hwndTarget: hwnd,
                },
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x04,
                    dwFlags: flags,
                    hwndTarget: hwnd,
                },
            ];
            RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RAWINPUTDEVICE>() as u32,
            ) != 0
        };
        if !register(RIDEV_INPUTSINK | RIDEV_DEVNOTIFY) && !register(RIDEV_INPUTSINK) {
            let err = GetLastError();
            if let Ok(mut sh) = shared.lock() {
                sh.error = Some(format!("RegisterRawInputDevices failed ({err})"));
            }
        }

        let mut real_names: Vec<String> = Vec::new();
        let mut virtual_names: Vec<String> = Vec::new();
        let mut next_scan = Instant::now();
        let mut next_xinput = Instant::now();
        let mut last_prune = Instant::now();
        loop {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let now = Instant::now();
            let rescan_requested = (*state_ptr).rescan.swap(false, Ordering::Relaxed);
            if now >= next_scan || rescan_requested {
                next_scan = now + SCAN_INTERVAL;
                let scan = enumerate_raw_devices();
                apply_scan(&shared, scan, &wake);
                let pnp = enumerate_pnp_devices();
                let (real, virtual_pads) = classify_xbox_pnp(&pnp);
                real_names = real.into_iter().map(|device| device.name).collect();
                virtual_names = virtual_pads.into_iter().map(|device| device.name).collect();
                next_xinput = now;
            }
            if now >= next_xinput {
                next_xinput = now + XINPUT_INTERVAL;
                poll_xinput(&shared, &wake, &real_names, &virtual_names);
            }
            if now >= last_prune {
                last_prune = now + Duration::from_millis(500);
                if let Ok(mut sh) = shared.lock() {
                    sh.keys_recent.retain(|_, (_, until)| *until > now);
                }
            }
            windows_sys::Win32::UI::WindowsAndMessaging::MsgWaitForMultipleObjectsEx(
                0,
                ptr::null(),
                16,
                windows_sys::Win32::UI::WindowsAndMessaging::QS_ALLINPUT,
                windows_sys::Win32::UI::WindowsAndMessaging::MWMO_INPUTAVAILABLE,
            );
        }
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), hinstance);
        drop(Box::from_raw(state_ptr));
    }
}

/// Stoppable owner of the shared monitor thread.
pub struct InputMonitor {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl InputMonitor {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Shared::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop);
        let join = match thread::Builder::new()
            .name("fod-tools-input".to_owned())
            .spawn(move || run_monitor(thread_shared, thread_stop, wake))
        {
            Ok(join) => Some(join),
            Err(err) => {
                if let Ok(mut sh) = shared.lock() {
                    sh.error = Some(format!("Input thread failed to start: {err}"));
                }
                None
            }
        };
        Self { shared, stop, join }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    pub fn set_keyboard_selection(&self, device_id: &str) -> bool {
        let Ok(mut guard) = self.shared.lock() else {
            return false;
        };
        let sh = &mut *guard;
        let trimmed = device_id.trim();
        if sh.selected_keyboard != trimmed {
            sh.selected_keyboard = trimmed.to_owned();
            let _ = release_all_keys(&mut sh.keys_down, &mut sh.keys_recent, Instant::now());
            true
        } else {
            false
        }
    }

    pub fn snapshot(&self) -> MonitorSnapshot {
        let Ok(sh) = self.shared.lock() else {
            return MonitorSnapshot::default();
        };
        MonitorSnapshot {
            keyboards: sh.keyboards.clone(),
            gamepads: sh.gamepads.clone(),
            gamepad_states: sh.gamepad_states.clone(),
            keys_down: sh.keys_down.clone(),
            keys_recent: sh.keys_recent.clone(),
            error: sh.error.clone(),
        }
    }
}

impl Drop for InputMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gamepad(id: &str, model: GamepadModel, is_virtual: bool) -> GamepadDevice {
        GamepadDevice {
            id: id.to_owned(),
            model,
            name: model.title().to_owned(),
            detail: "test".to_owned(),
            is_virtual,
        }
    }

    #[test]
    fn canonical_scan_code_distinguishes_extended_keys() {
        assert_eq!(canonical_scan_code(0x1c, 0), 0x001c);
        assert_eq!(canonical_scan_code(0x1c, RI_KEY_E0 as u16), 0x011c);
        assert_eq!(canonical_scan_code(0x45, RI_KEY_E1 as u16), 0x0245);
        // Pause may arrive as the E1 1D 45 sequence starting with MakeCode 0x1D.
        assert_eq!(canonical_scan_code(0x1d, RI_KEY_E1 as u16), 0x0245);
        assert_eq!(
            canonical_scan_code(0x38, (RI_KEY_E0 | RI_KEY_BREAK) as u16),
            0x0138
        );
    }

    #[test]
    fn duplicate_make_is_ignored_and_release_records_hold_time() {
        let mut down = HashMap::new();
        let mut recent = HashMap::new();
        let t0 = Instant::now();
        assert!(record_keyboard_event(
            &mut down,
            &mut recent,
            0x1e,
            false,
            t0
        ));
        // Auto-repeat MAKE while held: no reset, no visible change.
        assert!(!record_keyboard_event(
            &mut down,
            &mut recent,
            0x1e,
            false,
            t0 + Duration::from_millis(40)
        ));
        // A stray break for a key that was never pressed is ignored.
        assert!(!record_keyboard_event(
            &mut down,
            &mut recent,
            0x1f,
            true,
            t0 + Duration::from_millis(50)
        ));
        assert_eq!(down[&0x1e], t0);
        assert!(recent.is_empty());
        assert!(record_keyboard_event(
            &mut down,
            &mut recent,
            0x1e,
            true,
            t0 + Duration::from_millis(137)
        ));
        assert!(!down.contains_key(&0x1e));
        let (ms, until) = recent[&0x1e];
        assert_eq!(ms, 137);
        assert_eq!(until, t0 + Duration::from_millis(137) + HOLD_MS_RECENT);
    }

    #[test]
    fn recent_hold_time_is_shown_for_one_second() {
        let t0 = Instant::now();
        let snap = MonitorSnapshot {
            keys_down: HashMap::new(),
            keys_recent: HashMap::from([(0x1e, (250u32, t0 + HOLD_MS_RECENT))]),
            ..Default::default()
        };
        assert_eq!(snap.recent_ms(0x1e, t0), Some(250));
        assert_eq!(
            snap.recent_ms(0x1e, t0 + Duration::from_millis(999)),
            Some(250)
        );
        assert_eq!(snap.recent_ms(0x1e, t0 + Duration::from_millis(1000)), None);
        assert_eq!(snap.recent_ms(0x1f, t0), None);
        let held = MonitorSnapshot {
            keys_down: HashMap::from([(0x2a, t0)]),
            ..Default::default()
        };
        assert_eq!(
            held.held_ms(0x2a, t0 + Duration::from_millis(345)),
            Some(345)
        );
    }

    #[test]
    fn release_all_keys_finishes_held_timings() {
        let t0 = Instant::now();
        let mut down = HashMap::from([(0x1e, t0), (0x1f, t0)]);
        let mut recent = HashMap::new();
        assert!(release_all_keys(
            &mut down,
            &mut recent,
            t0 + Duration::from_millis(80)
        ));
        assert!(down.is_empty());
        assert_eq!(recent[&0x1e].0, 80);
        assert_eq!(recent[&0x1f].0, 80);
        assert!(!release_all_keys(&mut down, &mut recent, t0));
    }

    #[test]
    fn keyboard_filter_accepts_synthetic_events_and_respects_device_selection() {
        let keyboards = vec![
            KeyboardDevice {
                id: "hid:physical".to_owned(),
                label: "Keyboard".to_owned(),
                is_virtual: false,
            },
            KeyboardDevice {
                id: "root:virtual".to_owned(),
                label: "Virtual keyboard".to_owned(),
                is_virtual: true,
            },
        ];
        assert!(keyboard_accepted(&keyboards, "", "hid:physical"));
        assert!(!keyboard_accepted(&keyboards, "", "root:virtual"));
        assert!(keyboard_accepted(
            &keyboards,
            "root:virtual",
            "root:virtual"
        ));
        assert!(!keyboard_accepted(
            &keyboards,
            "root:virtual",
            "hid:physical"
        ));

        let mut sh = Shared::new();
        sh.keyboards = keyboards;
        sh.keyboard_handles
            .insert(0x10001, "hid:physical".to_owned());
        sh.keyboard_handles
            .insert(0x10002, "root:virtual".to_owned());
        // Synthetic input has a null device handle and is always accepted.
        assert!(sh.keyboard_accepted_for_handle(0));
        assert!(sh.keyboard_accepted_for_handle(0x10001));
        assert!(!sh.keyboard_accepted_for_handle(0x10002));
        assert!(!sh.keyboard_accepted_for_handle(0x9999));
        sh.selected_keyboard = "root:virtual".to_owned();
        assert!(sh.keyboard_accepted_for_handle(0x10002));
        assert!(!sh.keyboard_accepted_for_handle(0x10001));
    }

    #[test]
    fn xinput_conversion_maps_buttons_sticks_and_triggers() {
        let mut raw: XINPUT_GAMEPAD = unsafe { zeroed() };
        raw.wButtons = XINPUT_GAMEPAD_A
            | XINPUT_GAMEPAD_Y
            | XINPUT_GAMEPAD_LEFT_SHOULDER
            | XINPUT_GAMEPAD_RIGHT_SHOULDER
            | XINPUT_GAMEPAD_BACK
            | XINPUT_GAMEPAD_START
            | XINPUT_GAMEPAD_LEFT_THUMB
            | XINPUT_GAMEPAD_DPAD_LEFT
            | XINPUT_GAMEPAD_DPAD_UP;
        raw.bLeftTrigger = 255;
        raw.bRightTrigger = 0;
        raw.sThumbLX = 32767;
        raw.sThumbLY = 0;
        raw.sThumbRX = 0;
        raw.sThumbRY = 0;
        let state = gamepad_from_xinput(&raw);
        assert!(state.south);
        assert!(!state.east);
        assert!(!state.west);
        assert!(state.north);
        assert!(state.l1 && state.r1 && !state.r2);
        assert!(state.l3 && !state.r3);
        assert!(state.select && state.start);
        assert!(!state.guide && !state.share);
        assert!(state.dpad_left && state.dpad_up && !state.dpad_down && !state.dpad_right);
        assert!(state.left_trigger > 0.99 && state.l2);
        assert!(state.right_trigger < 0.01 && !state.r2);
        assert!(state.left_stick.0 > 0.95 && state.left_stick.1.abs() < 0.01);
        assert_eq!(state.right_stick, (0.0, 0.0));
        assert!(state.any_pressed());
        assert!(!GamepadState::default().any_pressed());
    }

    #[test]
    fn xinput_stick_center_jitter_is_suppressed() {
        let mut raw: XINPUT_GAMEPAD = unsafe { zeroed() };
        raw.sThumbLX = 1200;
        raw.sThumbLY = -900;
        let state = gamepad_from_xinput(&raw);
        assert_eq!(state.left_stick, (0.0, 0.0));
    }

    #[test]
    fn dualsense_usb_extended_report_is_parsed() {
        let mut report = vec![0u8; 64];
        report[0] = 0x01;
        // State starts at byte 1: LX, LY, RX, RY, L2, R2, counter, buttons[4]...
        report[1] = 255; // left stick right
        report[2] = 128;
        report[3] = 128;
        report[4] = 0; // right stick up
        report[5] = 200; // L2 analog
        report[6] = 0; // R2
        report[8] = 0x20 | 0x0f; // Cross + hat centered (0x0F = centered)
        report[9] = 0x01 | 0x04 | 0x10; // L1, L2 digital, Create
        report[10] = 0x01 | 0x02 | 0x04; // PS, touchpad, mute
        let state = parse_ps_report(GamepadModel::DualSense, &report).expect("report should parse");
        assert!(state.south && !state.east && !state.west && !state.north);
        assert!(state.l1 && !state.r1 && state.l2 && !state.r2);
        assert!(state.select && !state.start && state.guide && state.touchpad && state.mute);
        assert!(state.left_trigger > 0.7);
        assert!(state.right_trigger < 0.01 && !state.r2);
        assert!(state.left_stick.0 > 0.95);
        assert!(state.right_stick.1 > 0.9); // byte 0 = up => y up-positive
        assert!(!state.dpad_up && !state.dpad_right && !state.dpad_down && !state.dpad_left);
    }

    #[test]
    fn dualsense_bt_extended_report_is_parsed() {
        let mut report = vec![0u8; 78];
        report[0] = 0x31;
        report[1] = 0x07; // sequence tag
        // State starts at byte 2.
        report[2] = 128;
        report[3] = 0; // left stick up
        report[4] = 0;
        report[5] = 128;
        report[6] = 0;
        report[7] = 255; // R2
        report[9] = 0x80 | 0x04; // Triangle + hat down (4)
        report[10] = 0x02 | 0x08 | 0x20 | 0x80; // R1, R2 digital, Options, R3
        report[11] = 0x02; // touchpad only (DualSense)
        let state =
            parse_ps_report(GamepadModel::DualSenseEdge, &report).expect("report should parse");
        assert!(state.north && !state.south);
        assert!(state.r1 && state.r2 && !state.l1 && state.start && state.r3);
        assert!(!state.guide && state.touchpad && !state.mute);
        assert!(state.dpad_down && !state.dpad_up && !state.dpad_left && !state.dpad_right);
        assert!(state.left_stick.1 > 0.95);
        assert!(state.right_trigger > 0.99 && state.r2);
        assert!(state.left_trigger < 0.01 && !state.l2);
    }

    #[test]
    fn dualsense_simple_report_is_parsed() {
        let mut report = vec![0u8; 10];
        report[0] = 0x01;
        report[1] = 128;
        report[2] = 128;
        report[3] = 128;
        report[4] = 128;
        report[5] = 0x20; // Cross
        report[6] = 0x01; // L1
        report[7] = 0;
        report[8] = 128;
        report[9] = 0;
        let state = parse_ps_report(GamepadModel::DualSense, &report).expect("report should parse");
        assert!(state.south && state.l1);
        assert!(!state.guide && !state.mute);
        assert!((state.left_trigger - 128.0 / 255.0).abs() < 0.01);
    }

    #[test]
    fn dualshock4_usb_and_bt_reports_are_parsed() {
        // USB report 0x01: state starts at byte 1.
        let mut usb = vec![0u8; 64];
        usb[0] = 0x01;
        usb[1] = 0;
        usb[2] = 0; // left stick up-left
        usb[3] = 255;
        usb[4] = 128;
        usb[5] = 0x10 | 0x06; // Square + hat right (2)?? 6 = left; see below
        usb[6] = 0x01 | 0x08 | 0x20; // L1, R2 digital, Options
        usb[7] = 0x01; // PS
        usb[8] = 255; // L2
        usb[9] = 0; // R2
        let state = parse_ps_report(GamepadModel::DualShock4, &usb).expect("report should parse");
        assert!(state.west && !state.south && !state.east && !state.north);
        assert!(state.l1 && !state.r1 && state.l2 && state.r2);
        assert!(state.start && state.guide && !state.touchpad && !state.mute);
        assert!(state.dpad_left && !state.dpad_up && !state.dpad_down && !state.dpad_right);
        assert!(state.left_trigger > 0.99);
        assert!(state.right_trigger > 0.99); // digital bit promotes zero analog

        // Bluetooth extended report 0x11: two extra bytes, state starts at byte 3.
        let mut bt = vec![0u8; 78];
        bt[0] = 0x11;
        bt[1] = 0xc0;
        bt[2] = 0x00;
        bt[3] = 128;
        bt[4] = 255; // left stick down
        bt[5] = 128;
        bt[6] = 0; // right stick up
        bt[7] = 0x08 | 0x08; // Cross? 0x08 = North bit? Cross is 0x20; Triangle is 0x80.
        bt[7] = 0x20 | 0x00; // Cross + hat up
        bt[8] = 0x02 | 0x40; // R1 + L3
        bt[9] = 0x02; // touchpad (not reported as touchpad for DS4? parsed on bit1)
        bt[10] = 0;
        bt[11] = 128;
        let state = parse_ps_report(GamepadModel::DualShock4, &bt).expect("report should parse");
        assert!(state.south && !state.north);
        assert!(state.r1 && state.l3);
        assert!(state.dpad_up && !state.dpad_down);
        assert!(state.left_stick.1 < -0.95); // byte 255 = down
        assert!(state.right_stick.1 > 0.95); // byte 0 = up
        assert!(state.left_trigger < 0.01); // bt[10] = 0
        assert!((state.right_trigger - 128.0 / 255.0).abs() < 0.01); // bt[11] = 128
    }

    #[test]
    fn invalid_reports_are_rejected() {
        assert!(parse_ps_report(GamepadModel::DualSense, &[]).is_none());
        assert!(parse_ps_report(GamepadModel::DualSense, &[0x01, 0, 0]).is_none());
        assert!(parse_ps_report(GamepadModel::DualSense, &[0x02; 64]).is_none());
        assert!(parse_ps_report(GamepadModel::DualShock4, &[0x01, 1, 2, 3]).is_none());
        assert!(parse_ps_report(GamepadModel::DualShock4, &[0x99; 64]).is_none());
        assert!(parse_ps_report(GamepadModel::Xbox, &[0x01; 64]).is_none());
    }

    #[test]
    fn ids_and_virtual_detection() {
        assert_eq!(model_from_device_id("xinput:2"), Some(GamepadModel::Xbox));
        assert_eq!(
            model_from_device_id("hid:\\\\?\\HID#VID_054C&PID_0CE6#7&1&0&0000#{guid}"),
            Some(GamepadModel::DualSense)
        );
        assert_eq!(
            model_from_device_id("hid:\\\\?\\HID#VID_054C&PID_0DF2#abc"),
            Some(GamepadModel::DualSenseEdge)
        );
        assert_eq!(
            model_from_device_id("hid:\\\\?\\HID#VID_054C&PID_09CC#abc"),
            Some(GamepadModel::DualShock4)
        );
        assert_eq!(
            model_from_device_id("hid:\\\\?\\HID#VID_054C&PID_05C4#abc"),
            Some(GamepadModel::DualShock4)
        );
        assert_eq!(
            model_from_device_id("hid:\\\\?\\HID#VID_1234&PID_5678#x"),
            None
        );
        assert_eq!(model_from_device_id(""), None);
        assert!(GamepadModel::DualSenseEdge.family() == GamepadFamily::PlayStation);
        assert!(GamepadModel::DualShock4.family() == GamepadFamily::PlayStation);
        assert!(GamepadModel::Xbox.family() == GamepadFamily::Xbox);

        assert!(is_virtual_path(
            "\\\\?\\ROOT#FEIZHI_VIRTUAL_KEYBOARD#0000#{884b96c3}"
        ));
        assert!(is_virtual_path("\\\\?\\HID#VID_1234&PID_5678#virtual#x"));
        assert!(!is_virtual_path(
            "\\\\?\\HID#VID_0C45&PID_80B7&MI_00#8&17e1a546&0&0000#{884b96c3}"
        ));
        assert_eq!(
            keyboard_base_label("\\\\?\\HID#VID_0C45&PID_80B7&MI_00#8&17e1a546&0&0000#{x}"),
            "Keyboard · VID_0C45:PID_80B7"
        );
        assert!(is_virtual_instance(
            "ROOT\\GENITECH_VIRTUAL_GAMEPAD_DEVICE\\0000"
        ));
        assert!(!is_virtual_instance("USB\\VID_045E&PID_0B13\\5&1234&0&1"));
    }

    #[test]
    fn pnp_classification_finds_real_and_virtual_pads() {
        let devices = vec![
            PnpDevice {
                class: "XboxComposite".to_owned(),
                name: "Xbox Wireless Controller".to_owned(),
                instance: "USB\\VID_045E&PID_0B13\\5&1&0&1".to_owned(),
            },
            PnpDevice {
                class: "System".to_owned(),
                name: "GeniTech Virtual Gamepad Device".to_owned(),
                instance: "ROOT\\GENITECH_VIRTUAL_GAMEPAD_DEVICE\\0000".to_owned(),
            },
            PnpDevice {
                class: "System".to_owned(),
                name: "AMD GPIO Controller".to_owned(),
                instance: "ACPI\\AMDIF030\\0".to_owned(),
            },
            PnpDevice {
                class: "HIDClass".to_owned(),
                name: "HID-совместимый игровой контроллер".to_owned(),
                instance: "HID\\VID_054C&PID_0CE6\\8&1&0&1".to_owned(),
            },
        ];
        let (real, virtual_pads) = classify_xbox_pnp(&devices);
        assert_eq!(real.len(), 1);
        assert_eq!(real[0].name, "Xbox Wireless Controller");
        assert_eq!(virtual_pads.len(), 1);
        assert_eq!(virtual_pads[0].name, "GeniTech Virtual Gamepad Device");
    }

    #[test]
    fn auto_gamepad_skips_virtual_and_explicit_selection_is_respected() {
        let mut snap = MonitorSnapshot::default();
        let virtual_pad = gamepad("xinput:0", GamepadModel::Xbox, true);
        let physical_ps = gamepad(
            "hid:\\\\?\\HID#VID_054C&PID_0CE6#x",
            GamepadModel::DualSense,
            false,
        );
        snap.gamepads = vec![virtual_pad.clone(), physical_ps.clone()];
        snap.gamepad_states = HashMap::from([
            (virtual_pad.id.clone(), GamepadState::default()),
            (
                physical_ps.id.clone(),
                GamepadState {
                    south: true,
                    ..Default::default()
                },
            ),
        ]);

        // Auto: skips the virtual pad and picks the physical DualSense.
        let auto = snap.resolve_gamepad("");
        assert_eq!(
            auto.device.map(|d| d.id.as_str()),
            Some(physical_ps.id.as_str())
        );
        assert_eq!(auto.model, GamepadModel::DualSense);
        assert!(auto.state.map(|s| s.south).unwrap_or(false));

        // Explicit selection of the virtual pad is allowed.
        let explicit = snap.resolve_gamepad("xinput:0");
        assert_eq!(explicit.device.map(|d| d.id.as_str()), Some("xinput:0"));
        assert_eq!(explicit.model, GamepadModel::Xbox);
        assert!(explicit.device.map(|d| d.is_virtual).unwrap_or(false));

        // Only virtual pads: auto waits instead of selecting one.
        snap.gamepads = vec![virtual_pad];
        let waiting = snap.resolve_gamepad("");
        assert!(waiting.device.is_none());
        assert_eq!(waiting.model, GamepadModel::Xbox);

        // Missing explicit PS selection keeps the PS shape for the waiting state.
        let missing = snap.resolve_gamepad("hid:\\\\?\\HID#VID_054C&PID_09CC#gone");
        assert!(missing.device.is_none());
        assert_eq!(missing.model, GamepadModel::DualShock4);
        assert_eq!(missing.model.family(), GamepadFamily::PlayStation);
    }

    #[test]
    fn xinput_battery_maps_wired_and_levels() {
        use windows_sys::Win32::UI::Input::XboxController::{
            BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH, BATTERY_TYPE_UNKNOWN,
        };

        // Wired (USB cable or a wired pad) is shown as USB regardless of level.
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_WIRED, BATTERY_LEVEL_FULL),
            GamepadBattery::Wired
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_WIRED, BATTERY_LEVEL_EMPTY),
            GamepadBattery::Wired
        );
        // Wireless packs: XInput's four levels map to coarse percentages.
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_ALKALINE, BATTERY_LEVEL_EMPTY),
            GamepadBattery::Percent(0)
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_NIMH, BATTERY_LEVEL_LOW),
            GamepadBattery::Percent(33)
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_NIMH, BATTERY_LEVEL_MEDIUM),
            GamepadBattery::Percent(66)
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_FULL),
            GamepadBattery::Percent(100)
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_DISCONNECTED, BATTERY_LEVEL_FULL),
            GamepadBattery::Unknown
        );
        assert_eq!(
            battery_from_xinput_info(BATTERY_TYPE_NIMH, 7),
            GamepadBattery::Unknown
        );
    }
}
