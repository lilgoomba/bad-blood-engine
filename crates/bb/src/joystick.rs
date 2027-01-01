//! SDL2 joystick & game-controller support faithful to `GAME.EXE` (`0x0c850`, `0x0c927`, `0x0e850..0x0ec27`).
//!
//! Original DOS behavior:
//! - Options -> "use joystick" detects a joystick (`MSG.C00` #34 if none), prompts to center and press a button
//!   (`MSG.C00` #35; Esc cancels and disables joystick), and calibrates the center offset.
//! - Stick axes map to the 4 cardinal directions (N/S/E/W) using a 25% deadzone and dominant-axis selection
//!   (`|y| > |x|` picks N/S; `|x| >= |y|` picks E/W).
//! - Button 1 = Fire/Attack in gameplay, Confirm in menus.
//! - Button 2 = Right-side icon-bar menu (Talk/Inventory/Examine/Use/Options) in gameplay, Cancel in menus.
//! - Both buttons pressed together = Pick up / Get (`G`).
//! - Mapped SDL2 GameControllers also get convenience bindings for X/Y/shoulders/Start/Back and D-pad.

use bb_assets::world::Direction;
use sdl2::controller::{Axis, Button, GameController};
use sdl2::joystick::{HatState, Joystick};
use std::path::Path;

/// Default analog deadzone (~25% of `i16::MAX`, matching `GAME.EXE` `0x0c919: shr bx, 2`).
pub const DEFAULT_DEADZONE: i16 = 8000;

/// Original `GAME.EXE` `DS:0x3358` Y-coordinates of the 5 right-side TV frame icons
/// (Talk, Inventory, Examine, Use, Options), at `x = 0xea` (234).
pub const ICON_BAR_X: i32 = 234;
pub const ICON_BAR_Y: [i32; 5] = [74, 93, 112, 131, 150];
pub const ICON_BAR_LABELS: [&str; 5] = ["Talk", "Inventory", "Examine", "Use", "Options"];

/// `MSG.C00` index when no joystick is detected (`GAME.EXE` `0x011af`).
pub const MSG_NO_JOYSTICK: usize = 0x22;
/// `MSG.C00` index for the center-and-press-button calibration prompt (`GAME.EXE` `0x011ef`).
pub const MSG_CALIBRATE_JOYSTICK: usize = 0x23;

/// Exact `GAME.EXE` `0x0e945..0x0ea25` dominant-axis 4-way stick-to-direction mapping.
///
/// Axes within `[-deadzone, +deadzone]` are zeroed. When both axes exceed the deadzone,
/// vertical wins iff `|y| > |x|`; otherwise horizontal wins.
pub fn map_axis_to_direction(x: i16, y: i16, deadzone: i16) -> Option<Direction> {
    let dz = deadzone.unsigned_abs() as i32;
    let mut dx = x as i32;
    let mut dy = y as i32;
    if dx.abs() <= dz {
        dx = 0;
    }
    if dy.abs() <= dz {
        dy = 0;
    }
    if dx != 0 && dy != 0 {
        if dy.abs() > dx.abs() {
            dx = 0;
        } else {
            dy = 0;
        }
    }
    if dy < 0 {
        Some(Direction::North)
    } else if dy > 0 {
        Some(Direction::South)
    } else if dx > 0 {
        Some(Direction::East)
    } else if dx < 0 {
        Some(Direction::West)
    } else {
        None
    }
}

/// Maps an SDL2 joystick hat state to a cardinal direction.
pub fn map_hat_to_direction(hat: HatState) -> Option<Direction> {
    match hat {
        HatState::Up | HatState::RightUp | HatState::LeftUp => Some(Direction::North),
        HatState::Down | HatState::RightDown | HatState::LeftDown => Some(Direction::South),
        HatState::Right => Some(Direction::East),
        HatState::Left => Some(Direction::West),
        HatState::Centered => None,
    }
}

/// Reads the saved `use_joystick` preference from `settings.ini`, if present.
pub fn load_saved_joystick_enabled(path: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("use_joystick=") {
            match val.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => return Some(true),
                "0" | "false" | "no" | "off" => return Some(false),
                _ => {}
            }
        }
    }
    None
}

/// Persists `use_joystick` to `settings.ini`, preserving all other keys (e.g. `music_device`).
pub fn save_joystick_enabled(path: &Path, enabled: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut lines: Vec<String> = std::fs::read_to_string(path).unwrap_or_default().lines().filter(|l| !l.trim().starts_with("use_joystick=")).map(String::from).collect();
    lines.push(format!("use_joystick={}", if enabled { "true" } else { "false" }));
    std::fs::write(path, lines.join("\n") + "\n")
}

/// Logical button action emitted by a controller or raw joystick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoyAction {
    /// Original Button 1: Fire/Attack in gameplay, Confirm in menus.
    Primary,
    /// Original Button 2: Icon-bar menu in gameplay, Cancel in menus.
    Secondary,
    /// Original Both Buttons (1+2): Pick up / Get (`G`).
    Get,
    /// Gamepad convenience shortcuts.
    Talk,
    Inventory,
    Examine,
    Use,
    Options,
}

/// Manages SDL2 GameController (preferred) and raw Joystick fallback with hot-plugging.
/// Never fails or panics when no controller or joystick driver is present.
pub struct JoystickManager {
    gc_sub: Option<sdl2::GameControllerSubsystem>,
    joy_sub: Option<sdl2::JoystickSubsystem>,
    controller: Option<GameController>,
    raw_joy: Option<Joystick>,
    pub center_x: i16,
    pub center_y: i16,
    pub deadzone: i16,
    axis_x: i16,
    axis_y: i16,
    dpad_dir: Option<Direction>,
    btn1_down: bool,
    btn2_down: bool,
    both_chord_consumed: bool,
}

impl JoystickManager {
    /// Initializes SDL2 GameController and Joystick subsystems gracefully.
    pub fn init(sdl: &sdl2::Sdl) -> Self {
        let gc_sub = sdl.game_controller().ok();
        let joy_sub = sdl.joystick().ok();
        let mut mgr = Self {
            gc_sub,
            joy_sub,
            controller: None,
            raw_joy: None,
            center_x: 0,
            center_y: 0,
            deadzone: DEFAULT_DEADZONE,
            axis_x: 0,
            axis_y: 0,
            dpad_dir: None,
            btn1_down: false,
            btn2_down: false,
            both_chord_consumed: false,
        };
        mgr.scan_and_open_first();
        mgr
    }

    pub fn is_connected(&self) -> bool {
        self.controller.is_some() || self.raw_joy.is_some()
    }

    pub fn scan_and_open_first(&mut self) {
        if self.is_connected() {
            return;
        }
        let count = self.joy_sub.as_ref().and_then(|j| j.num_joysticks().ok()).unwrap_or(0);
        for idx in 0..count {
            if self.try_open(idx) {
                break;
            }
        }
    }

    fn try_open(&mut self, device_index: u32) -> bool {
        if let Some(gc) = &self.gc_sub {
            if gc.is_game_controller(device_index) {
                if let Ok(c) = gc.open(device_index) {
                    self.raw_joy = None;
                    self.controller = Some(c);
                    self.reset_axes();
                    return true;
                }
            }
        }
        if let Some(js) = &self.joy_sub {
            if let Ok(j) = js.open(device_index) {
                self.controller = None;
                self.raw_joy = Some(j);
                self.reset_axes();
                return true;
            }
        }
        false
    }

    fn reset_axes(&mut self) {
        self.axis_x = 0;
        self.axis_y = 0;
        self.dpad_dir = None;
        self.btn1_down = false;
        self.btn2_down = false;
        self.both_chord_consumed = false;
    }

    pub fn on_controller_added(&mut self, which: u32) {
        if self.controller.is_none() {
            let _ = self.try_open(which);
        }
    }

    pub fn on_controller_removed(&mut self, instance_id: u32) {
        if self.controller.as_ref().is_some_and(|c| c.instance_id() == instance_id) {
            self.controller = None;
            self.reset_axes();
            self.scan_and_open_first();
        }
    }

    pub fn on_joy_added(&mut self, which: u32) {
        if !self.is_connected() {
            let _ = self.try_open(which);
        }
    }

    pub fn on_joy_removed(&mut self, instance_id: u32) {
        if self.raw_joy.as_ref().is_some_and(|j| j.instance_id() == instance_id) {
            self.raw_joy = None;
            self.reset_axes();
            self.scan_and_open_first();
        }
    }

    /// Samples current stick position as the calibrated center (`GAME.EXE` `0x0123e`).
    pub fn calibrate_center(&mut self) {
        self.center_x = self.axis_x.clamp(-16000, 16000);
        self.center_y = self.axis_y.clamp(-16000, 16000);
    }

    pub fn on_controller_axis(&mut self, instance_id: u32, axis: Axis, value: i16) {
        if !self.controller.as_ref().is_some_and(|c| c.instance_id() == instance_id) {
            return;
        }
        match axis {
            Axis::LeftX => self.axis_x = value,
            Axis::LeftY => self.axis_y = value,
            _ => {}
        }
    }

    pub fn on_joy_axis(&mut self, instance_id: u32, axis_idx: u8, value: i16) {
        // Ignore raw joystick events if a mapped GameController is active
        if self.controller.is_some() {
            return;
        }
        if !self.raw_joy.as_ref().is_some_and(|j| j.instance_id() == instance_id) {
            return;
        }
        match axis_idx {
            0 => self.axis_x = value,
            1 => self.axis_y = value,
            _ => {}
        }
    }

    pub fn on_joy_hat(&mut self, instance_id: u32, hat_idx: u8, state: HatState) {
        if self.controller.is_some() || hat_idx != 0 {
            return;
        }
        if !self.raw_joy.as_ref().is_some_and(|j| j.instance_id() == instance_id) {
            return;
        }
        self.dpad_dir = map_hat_to_direction(state);
    }

    pub fn on_controller_button(&mut self, instance_id: u32, button: Button, pressed: bool) -> Option<JoyAction> {
        if !self.controller.as_ref().is_some_and(|c| c.instance_id() == instance_id) {
            return None;
        }
        match button {
            Button::DPadUp => {
                self.dpad_dir = if pressed { Some(Direction::North) } else { self.poll_dpad() };
                None
            }
            Button::DPadDown => {
                self.dpad_dir = if pressed { Some(Direction::South) } else { self.poll_dpad() };
                None
            }
            Button::DPadLeft => {
                self.dpad_dir = if pressed { Some(Direction::West) } else { self.poll_dpad() };
                None
            }
            Button::DPadRight => {
                self.dpad_dir = if pressed { Some(Direction::East) } else { self.poll_dpad() };
                None
            }
            Button::A => self.handle_primary_secondary(true, pressed),
            Button::B => self.handle_primary_secondary(false, pressed),
            Button::X if pressed => Some(JoyAction::Get),
            Button::Y if pressed => Some(JoyAction::Talk),
            Button::LeftShoulder if pressed => Some(JoyAction::Inventory),
            Button::RightShoulder if pressed => Some(JoyAction::Use),
            Button::Back if pressed => Some(JoyAction::Examine),
            Button::Start if pressed => Some(JoyAction::Options),
            _ => None,
        }
    }

    pub fn on_joy_button(&mut self, instance_id: u32, button_idx: u8, pressed: bool) -> Option<JoyAction> {
        if self.controller.is_some() {
            return None;
        }
        if !self.raw_joy.as_ref().is_some_and(|j| j.instance_id() == instance_id) {
            return None;
        }
        match button_idx {
            0 => self.handle_primary_secondary(true, pressed),
            1 => self.handle_primary_secondary(false, pressed),
            _ => None,
        }
    }

    /// Handles original DOS Button 1, Button 2, and Both-Buttons chord (`GAME.EXE` `0x0e879..0x0e945`).
    fn handle_primary_secondary(&mut self, is_primary: bool, pressed: bool) -> Option<JoyAction> {
        if is_primary {
            self.btn1_down = pressed;
        } else {
            self.btn2_down = pressed;
        }
        if self.btn1_down && self.btn2_down {
            self.both_chord_consumed = true;
            return Some(JoyAction::Get);
        }
        if !self.btn1_down && !self.btn2_down {
            self.both_chord_consumed = false;
            return None;
        }
        if pressed && !self.both_chord_consumed {
            Some(if is_primary { JoyAction::Primary } else { JoyAction::Secondary })
        } else {
            None
        }
    }

    fn poll_dpad(&self) -> Option<Direction> {
        let c = self.controller.as_ref()?;
        if c.button(Button::DPadUp) {
            Some(Direction::North)
        } else if c.button(Button::DPadDown) {
            Some(Direction::South)
        } else if c.button(Button::DPadRight) {
            Some(Direction::East)
        } else if c.button(Button::DPadLeft) {
            Some(Direction::West)
        } else {
            None
        }
    }

    /// Returns the currently held movement direction (D-pad / hat takes priority over analog stick).
    pub fn current_direction(&self) -> Option<Direction> {
        if let Some(d) = self.dpad_dir {
            return Some(d);
        }
        let rx = self.axis_x.saturating_sub(self.center_x);
        let ry = self.axis_y.saturating_sub(self.center_y);
        map_axis_to_direction(rx, ry, self.deadzone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_direction_mapping_matches_game_exe() {
        // Inside deadzone -> None
        assert_eq!(map_axis_to_direction(0, 0, DEFAULT_DEADZONE), None);
        assert_eq!(map_axis_to_direction(8000, -8000, DEFAULT_DEADZONE), None);

        // Pure cardinals
        assert_eq!(map_axis_to_direction(0, -16000, DEFAULT_DEADZONE), Some(Direction::North));
        assert_eq!(map_axis_to_direction(0, 16000, DEFAULT_DEADZONE), Some(Direction::South));
        assert_eq!(map_axis_to_direction(16000, 0, DEFAULT_DEADZONE), Some(Direction::East));
        assert_eq!(map_axis_to_direction(-16000, 0, DEFAULT_DEADZONE), Some(Direction::West));

        // Diagonals: vertical wins iff |y| > |x|, horizontal wins on tie (|x| >= |y|)
        assert_eq!(map_axis_to_direction(12000, -20000, DEFAULT_DEADZONE), Some(Direction::North));
        assert_eq!(map_axis_to_direction(20000, -12000, DEFAULT_DEADZONE), Some(Direction::East));
        assert_eq!(map_axis_to_direction(15000, 15000, DEFAULT_DEADZONE), Some(Direction::East));
        assert_eq!(map_axis_to_direction(-15000, -15000, DEFAULT_DEADZONE), Some(Direction::West));

        // Extremes (i16::MIN must not overflow abs)
        assert_eq!(map_axis_to_direction(i16::MIN, 0, DEFAULT_DEADZONE), Some(Direction::West));
        assert_eq!(map_axis_to_direction(0, i16::MIN, DEFAULT_DEADZONE), Some(Direction::North));
    }

    #[test]
    fn hat_direction_mapping() {
        assert_eq!(map_hat_to_direction(HatState::Centered), None);
        assert_eq!(map_hat_to_direction(HatState::Up), Some(Direction::North));
        assert_eq!(map_hat_to_direction(HatState::Down), Some(Direction::South));
        assert_eq!(map_hat_to_direction(HatState::Right), Some(Direction::East));
        assert_eq!(map_hat_to_direction(HatState::Left), Some(Direction::West));
        assert_eq!(map_hat_to_direction(HatState::RightUp), Some(Direction::North));
    }

    #[test]
    fn settings_ini_persists_joystick_and_preserves_other_keys() {
        let dir = std::env::temp_dir().join(format!("bb_joy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.ini");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "music_device=tandy\n").unwrap();

        assert_eq!(load_saved_joystick_enabled(&path), None);
        save_joystick_enabled(&path, true).unwrap();
        assert_eq!(load_saved_joystick_enabled(&path), Some(true));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("music_device=tandy"));

        save_joystick_enabled(&path, false).unwrap();
        assert_eq!(load_saved_joystick_enabled(&path), Some(false));
        let text2 = std::fs::read_to_string(&path).unwrap();
        assert!(text2.contains("music_device=tandy"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
