//! XtMapper-inspired core input handling & PC-to-Android event translation module.
//!
//! Translates discrete PC peripheral inputs (keyboard keys, WASD D-pad matrices,
//! relative mouse deltas, mouse buttons, and scroll wheel ticks) into Android-style
//! multi-pointer `MotionEvent` streams (`ACTION_DOWN`, `ACTION_MOVE`, `ACTION_UP`)
//! with deterministic Pointer ID pooling, D-pad radius clamping, continuous FPS
//! mouse-aim panning with edge reset, and timed swipe gesture interpolation.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const MAX_ANDROID_POINTERS: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerTag {
    Dpad,
    MouseAim,
    Fire,
    Ads,
    Binding(u64),
    Swipe(u64),
    Wheel,
}

impl PointerTag {
    pub fn label(&self) -> String {
        match self {
            Self::Dpad => "D-Pad".to_string(),
            Self::MouseAim => "Aim-Look".to_string(),
            Self::Fire => "Fire".to_string(),
            Self::Ads => "ADS/Scope".to_string(),
            Self::Binding(id) => format!("Bind#{id}"),
            Self::Swipe(id) => format!("Swipe#{id}"),
            Self::Wheel => "Wheel".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AndroidInputEvent {
    TouchDown {
        pointer_id: u8,
        x: f32,
        y: f32,
    },
    TouchMove {
        pointer_id: u8,
        x: f32,
        y: f32,
    },
    TouchUp {
        pointer_id: u8,
        x: f32,
        y: f32,
    },
}

impl AndroidInputEvent {
    #[allow(dead_code)]
    pub fn pointer_id(&self) -> u8 {
        match self {
            Self::TouchDown { pointer_id, .. }
            | Self::TouchMove { pointer_id, .. }
            | Self::TouchUp { pointer_id, .. } => *pointer_id,
        }
    }

    pub fn format_for_hud(&self, width: u32, height: u32) -> String {
        match *self {
            Self::TouchDown { pointer_id, x, y } => format!(
                "ACTION_DOWN ptr={pointer_id} ({}, {})",
                (x * width as f32) as i32,
                (y * height as f32) as i32
            ),
            Self::TouchMove { pointer_id, x, y } => format!(
                "ACTION_MOVE ptr={pointer_id} ({}, {})",
                (x * width as f32) as i32,
                (y * height as f32) as i32
            ),
            Self::TouchUp { pointer_id, x, y } => format!(
                "ACTION_UP ptr={pointer_id} ({}, {})",
                (x * width as f32) as i32,
                (y * height as f32) as i32
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActivePointer {
    pub pointer_id: u8,
    pub tag: PointerTag,
    pub x: f32,
    pub y: f32,
}

/// Manages up to `MAX_ANDROID_POINTERS` simultaneous Android touch pointer IDs.
#[derive(Debug, Default)]
pub struct PointerPool {
    slots: [Option<ActivePointer>; MAX_ANDROID_POINTERS as usize],
    by_tag: HashMap<PointerTag, u8>,
}

impl PointerPool {
    pub fn allocate(&mut self, tag: PointerTag, x: f32, y: f32) -> Option<u8> {
        if let Some(&existing_id) = self.by_tag.get(&tag) {
            return Some(existing_id);
        }
        for id in 0..MAX_ANDROID_POINTERS {
            let idx = id as usize;
            if self.slots[idx].is_none() {
                let ptr = ActivePointer {
                    pointer_id: id,
                    tag,
                    x: x.clamp(0.01, 0.99),
                    y: y.clamp(0.01, 0.99),
                };
                self.slots[idx] = Some(ptr);
                self.by_tag.insert(tag, id);
                return Some(id);
            }
        }
        None
    }

    pub fn get_id(&self, tag: &PointerTag) -> Option<u8> {
        self.by_tag.get(tag).copied()
    }

    pub fn update_pos(&mut self, pointer_id: u8, x: f32, y: f32) -> bool {
        let idx = pointer_id as usize;
        if let Some(slot) = self.slots.get_mut(idx).and_then(|s| s.as_mut()) {
            let nx = x.clamp(0.01, 0.99);
            let ny = y.clamp(0.01, 0.99);
            if (slot.x - nx).abs() > 0.0005 || (slot.y - ny).abs() > 0.0005 {
                slot.x = nx;
                slot.y = ny;
                return true;
            }
        }
        false
    }

    pub fn release_tag(&mut self, tag: &PointerTag) -> Option<ActivePointer> {
        let id = self.by_tag.remove(tag)?;
        self.slots[id as usize].take()
    }

    pub fn release_all(&mut self) -> Vec<ActivePointer> {
        self.by_tag.clear();
        let mut released = Vec::new();
        for slot in &mut self.slots {
            if let Some(p) = slot.take() {
                released.push(p);
            }
        }
        released
    }

    pub fn active_summary(&self) -> Vec<(u8, String)> {
        self.slots
            .iter()
            .flatten()
            .map(|p| (p.pointer_id, p.tag.label()))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SwipeBinding {
    pub id: u64,
    pub label: String,
    pub key: String,
    pub start_x: f32,
    pub start_y: f32,
    pub end_x: f32,
    pub end_y: f32,
    pub duration_ms: u32,
}

impl Default for SwipeBinding {
    fn default() -> Self {
        Self {
            id: 1,
            label: "Quick Swipe".to_string(),
            key: "V".to_string(),
            start_x: 0.50,
            start_y: 0.70,
            end_x: 0.50,
            end_y: 0.30,
            duration_ms: 140,
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveSwipe {
    tag: PointerTag,
    pointer_id: u8,
    start_x: f32,
    start_y: f32,
    end_x: f32,
    end_y: f32,
    started_at: Instant,
    duration: Duration,
}

#[derive(Debug, Clone)]
pub struct DpadInput {
    pub enabled: bool,
    pub center_x: f32,
    pub center_y: f32,
    pub radius: f32,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub walk_modifier: bool,
}

#[derive(Debug, Clone)]
pub struct AimInput {
    pub enabled: bool,
    pub locked: bool,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub sensitivity: f32,
    pub delta_x: f32,
    pub delta_y: f32,
    pub pan_radius_limit: f32,
}

#[derive(Debug, Clone)]
pub struct DiscreteBindingInput {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub hold_mode: bool,
    pub pressed: bool,
}

/// Core XtMapper translator: maintains multi-touch pointer states and converts
/// desktop keyboard/mouse snapshots into ordered `AndroidInputEvent` sequences.
pub struct XtMapperCore {
    pub pool: PointerPool,
    prev_bindings: HashMap<u64, bool>,
    prev_swipes: HashMap<u64, bool>,
    active_swipes: Vec<ActiveSwipe>,
    aim_pos: Option<(f32, f32)>,
    prev_fire: bool,
    prev_ads: bool,
}

impl Default for XtMapperCore {
    fn default() -> Self {
        Self::new()
    }
}

impl XtMapperCore {
    pub fn new() -> Self {
        Self {
            pool: PointerPool::default(),
            prev_bindings: HashMap::new(),
            prev_swipes: HashMap::new(),
            active_swipes: Vec::new(),
            aim_pos: None,
            prev_fire: false,
            prev_ads: false,
        }
    }

    pub fn reset(&mut self) -> Vec<AndroidInputEvent> {
        self.prev_bindings.clear();
        self.prev_swipes.clear();
        self.active_swipes.clear();
        self.aim_pos = None;
        self.prev_fire = false;
        self.prev_ads = false;
        self.pool
            .release_all()
            .into_iter()
            .map(|p| AndroidInputEvent::TouchUp {
                pointer_id: p.pointer_id,
                x: p.x,
                y: p.y,
            })
            .collect()
    }

    /// Processes one tick of D-pad, Mouse Aim, Fire/ADS, Tap/Hold, Swipe, and Wheel inputs.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dpad: &DpadInput,
        aim: &AimInput,
        fire_pressed: bool,
        fire_pos: (f32, f32),
        ads_pressed: bool,
        ads_pos: (f32, f32),
        bindings: &[DiscreteBindingInput],
        swipes: &[(SwipeBinding, bool)],
        wheel_steps: i32,
        wheel_anchor: (f32, f32),
    ) -> Vec<AndroidInputEvent> {
        let mut events = Vec::new();

        // 1. D-Pad 8-way directional vector + walk-modifier clamping
        self.step_dpad(dpad, &mut events);

        // 2. Tap / Hold discrete bindings
        self.step_bindings(bindings, &mut events);

        // 3. Timed Swipe Gestures & Mouse Wheel Swipe
        self.step_swipes(swipes, wheel_steps, wheel_anchor, &mut events);

        // 4. Relative Mouse Aim-Look + Fire/ADS
        self.step_aim(
            aim,
            fire_pressed,
            fire_pos,
            ads_pressed,
            ads_pos,
            &mut events,
        );

        events
    }

    fn step_dpad(&mut self, dpad: &DpadInput, events: &mut Vec<AndroidInputEvent>) {
        if !dpad.enabled {
            if let Some(p) = self.pool.release_tag(&PointerTag::Dpad) {
                events.push(AndroidInputEvent::TouchUp {
                    pointer_id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                });
            }
            return;
        }

        let mut dx = 0.0_f32;
        let mut dy = 0.0_f32;
        if dpad.up {
            dy -= 1.0;
        }
        if dpad.down {
            dy += 1.0;
        }
        if dpad.left {
            dx -= 1.0;
        }
        if dpad.right {
            dx += 1.0;
        }

        if dx != 0.0 || dy != 0.0 {
            let len = (dx * dx + dy * dy).sqrt();
            let scale = if dpad.walk_modifier { 0.55 } else { 1.0 };
            let r = dpad.radius.clamp(0.02, 0.35) * scale;
            let tx = (dpad.center_x + (dx / len) * r).clamp(0.01, 0.99);
            let ty = (dpad.center_y + (dy / len) * r).clamp(0.01, 0.99);

            if let Some(id) = self.pool.get_id(&PointerTag::Dpad) {
                if self.pool.update_pos(id, tx, ty) {
                    events.push(AndroidInputEvent::TouchMove {
                        pointer_id: id,
                        x: tx,
                        y: ty,
                    });
                }
            } else if let Some(id) = self
                .pool
                .allocate(PointerTag::Dpad, dpad.center_x, dpad.center_y)
            {
                events.push(AndroidInputEvent::TouchDown {
                    pointer_id: id,
                    x: dpad.center_x.clamp(0.01, 0.99),
                    y: dpad.center_y.clamp(0.01, 0.99),
                });
                self.pool.update_pos(id, tx, ty);
                events.push(AndroidInputEvent::TouchMove {
                    pointer_id: id,
                    x: tx,
                    y: ty,
                });
            }
        } else if let Some(p) = self.pool.release_tag(&PointerTag::Dpad) {
            events.push(AndroidInputEvent::TouchUp {
                pointer_id: p.pointer_id,
                x: p.x,
                y: p.y,
            });
        }
    }

    fn step_bindings(
        &mut self,
        bindings: &[DiscreteBindingInput],
        events: &mut Vec<AndroidInputEvent>,
    ) {
        for b in bindings {
            let tag = PointerTag::Binding(b.id);
            let was = self.prev_bindings.get(&b.id).copied().unwrap_or(false);
            if b.pressed && !was {
                self.prev_bindings.insert(b.id, true);
                if let Some(id) = self.pool.allocate(tag, b.x, b.y) {
                    let nx = b.x.clamp(0.01, 0.99);
                    let ny = b.y.clamp(0.01, 0.99);
                    events.push(AndroidInputEvent::TouchDown {
                        pointer_id: id,
                        x: nx,
                        y: ny,
                    });
                    if !b.hold_mode {
                        if let Some(p) = self.pool.release_tag(&tag) {
                            events.push(AndroidInputEvent::TouchUp {
                                pointer_id: p.pointer_id,
                                x: p.x,
                                y: p.y,
                            });
                        }
                    }
                }
            } else if !b.pressed && was {
                self.prev_bindings.insert(b.id, false);
                if b.hold_mode {
                    if let Some(p) = self.pool.release_tag(&tag) {
                        events.push(AndroidInputEvent::TouchUp {
                            pointer_id: p.pointer_id,
                            x: p.x,
                            y: p.y,
                        });
                    }
                }
            }
        }
    }

    fn step_swipes(
        &mut self,
        swipes: &[(SwipeBinding, bool)],
        wheel_steps: i32,
        wheel_anchor: (f32, f32),
        events: &mut Vec<AndroidInputEvent>,
    ) {
        for (sw, pressed) in swipes {
            let was = self.prev_swipes.get(&sw.id).copied().unwrap_or(false);
            if *pressed && !was {
                self.prev_swipes.insert(sw.id, true);
                let tag = PointerTag::Swipe(sw.id);
                if let Some(id) = self.pool.allocate(tag, sw.start_x, sw.start_y) {
                    events.push(AndroidInputEvent::TouchDown {
                        pointer_id: id,
                        x: sw.start_x.clamp(0.01, 0.99),
                        y: sw.start_y.clamp(0.01, 0.99),
                    });
                    self.active_swipes.push(ActiveSwipe {
                        tag,
                        pointer_id: id,
                        start_x: sw.start_x.clamp(0.01, 0.99),
                        start_y: sw.start_y.clamp(0.01, 0.99),
                        end_x: sw.end_x.clamp(0.01, 0.99),
                        end_y: sw.end_y.clamp(0.01, 0.99),
                        started_at: Instant::now(),
                        duration: Duration::from_millis(sw.duration_ms.max(24) as u64),
                    });
                }
            } else if !*pressed && was {
                self.prev_swipes.insert(sw.id, false);
            }
        }

        if wheel_steps != 0 && self.pool.get_id(&PointerTag::Wheel).is_none() {
            let dir = if wheel_steps > 0 { -0.14 } else { 0.14 };
            let sy = wheel_anchor.1.clamp(0.15, 0.85);
            let ey = (sy + dir).clamp(0.05, 0.95);
            let sx = wheel_anchor.0.clamp(0.05, 0.95);
            if let Some(id) = self.pool.allocate(PointerTag::Wheel, sx, sy) {
                events.push(AndroidInputEvent::TouchDown {
                    pointer_id: id,
                    x: sx,
                    y: sy,
                });
                self.active_swipes.push(ActiveSwipe {
                    tag: PointerTag::Wheel,
                    pointer_id: id,
                    start_x: sx,
                    start_y: sy,
                    end_x: sx,
                    end_y: ey,
                    started_at: Instant::now(),
                    duration: Duration::from_millis(90),
                });
            }
        }

        let mut completed = Vec::new();
        for (idx, sw) in self.active_swipes.iter().enumerate() {
            let t = (sw.started_at.elapsed().as_secs_f32() / sw.duration.as_secs_f32())
                .clamp(0.0, 1.0);
            let ix = sw.start_x + (sw.end_x - sw.start_x) * t;
            let iy = sw.start_y + (sw.end_y - sw.start_y) * t;
            if self.pool.update_pos(sw.pointer_id, ix, iy) {
                events.push(AndroidInputEvent::TouchMove {
                    pointer_id: sw.pointer_id,
                    x: ix,
                    y: iy,
                });
            }
            if t >= 1.0 {
                completed.push(idx);
            }
        }

        for idx in completed.into_iter().rev() {
            let sw = self.active_swipes.remove(idx);
            if let Some(p) = self.pool.release_tag(&sw.tag) {
                events.push(AndroidInputEvent::TouchUp {
                    pointer_id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                });
            }
        }
    }

    fn step_aim(
        &mut self,
        aim: &AimInput,
        fire_pressed: bool,
        fire_pos: (f32, f32),
        ads_pressed: bool,
        ads_pos: (f32, f32),
        events: &mut Vec<AndroidInputEvent>,
    ) {
        if aim.enabled && aim.locked {
            if aim.delta_x.abs() > 0.0001 || aim.delta_y.abs() > 0.0001 {
                let (cx, cy) = match self.aim_pos {
                    Some(pos) => pos,
                    None => {
                        let ax = aim.anchor_x.clamp(0.05, 0.95);
                        let ay = aim.anchor_y.clamp(0.05, 0.95);
                        if let Some(id) = self.pool.allocate(PointerTag::MouseAim, ax, ay) {
                            events.push(AndroidInputEvent::TouchDown {
                                pointer_id: id,
                                x: ax,
                                y: ay,
                            });
                            self.aim_pos = Some((ax, ay));
                        }
                        (ax, ay)
                    }
                };

                let nx = cx + aim.delta_x * aim.sensitivity;
                let ny = cy + aim.delta_y * aim.sensitivity;
                let limit = aim.pan_radius_limit.clamp(0.10, 0.45);
                let out_of_bounds = (nx - aim.anchor_x).abs() > limit
                    || (ny - aim.anchor_y).abs() > limit
                    || nx <= 0.03
                    || nx >= 0.97
                    || ny <= 0.03
                    || ny >= 0.97;

                if out_of_bounds {
                    // Edge reset: lift aim finger, re-anchor at aim center, and continue pan
                    if let Some(p) = self.pool.release_tag(&PointerTag::MouseAim) {
                        events.push(AndroidInputEvent::TouchUp {
                            pointer_id: p.pointer_id,
                            x: p.x,
                            y: p.y,
                        });
                    }
                    let ax = aim.anchor_x.clamp(0.05, 0.95);
                    let ay = aim.anchor_y.clamp(0.05, 0.95);
                    if let Some(id) = self.pool.allocate(PointerTag::MouseAim, ax, ay) {
                        events.push(AndroidInputEvent::TouchDown {
                            pointer_id: id,
                            x: ax,
                            y: ay,
                        });
                        let rx = (ax + aim.delta_x * aim.sensitivity).clamp(0.03, 0.97);
                        let ry = (ay + aim.delta_y * aim.sensitivity).clamp(0.03, 0.97);
                        self.pool.update_pos(id, rx, ry);
                        events.push(AndroidInputEvent::TouchMove {
                            pointer_id: id,
                            x: rx,
                            y: ry,
                        });
                        self.aim_pos = Some((rx, ry));
                    }
                } else if let Some(id) = self.pool.get_id(&PointerTag::MouseAim) {
                    if self.pool.update_pos(id, nx, ny) {
                        events.push(AndroidInputEvent::TouchMove {
                            pointer_id: id,
                            x: nx,
                            y: ny,
                        });
                        self.aim_pos = Some((nx, ny));
                    }
                }
            }
        } else if self.aim_pos.take().is_some() {
            if let Some(p) = self.pool.release_tag(&PointerTag::MouseAim) {
                events.push(AndroidInputEvent::TouchUp {
                    pointer_id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                });
            }
        }

        // Fire pointer (independent multi-touch slot)
        if fire_pressed && !self.prev_fire {
            self.prev_fire = true;
            if let Some(id) = self.pool.allocate(PointerTag::Fire, fire_pos.0, fire_pos.1) {
                events.push(AndroidInputEvent::TouchDown {
                    pointer_id: id,
                    x: fire_pos.0.clamp(0.01, 0.99),
                    y: fire_pos.1.clamp(0.01, 0.99),
                });
            }
        } else if !fire_pressed && self.prev_fire {
            self.prev_fire = false;
            if let Some(p) = self.pool.release_tag(&PointerTag::Fire) {
                events.push(AndroidInputEvent::TouchUp {
                    pointer_id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                });
            }
        }

        // ADS / Scope pointer (independent multi-touch slot)
        if ads_pressed && !self.prev_ads {
            self.prev_ads = true;
            if let Some(id) = self.pool.allocate(PointerTag::Ads, ads_pos.0, ads_pos.1) {
                events.push(AndroidInputEvent::TouchDown {
                    pointer_id: id,
                    x: ads_pos.0.clamp(0.01, 0.99),
                    y: ads_pos.1.clamp(0.01, 0.99),
                });
            }
        } else if !ads_pressed && self.prev_ads {
            self.prev_ads = false;
            if let Some(p) = self.pool.release_tag(&PointerTag::Ads) {
                events.push(AndroidInputEvent::TouchUp {
                    pointer_id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_pool_allocates_unique_ids_for_concurrent_inputs() {
        let mut core = XtMapperCore::new();
        let dpad = DpadInput {
            enabled: true,
            center_x: 0.2,
            center_y: 0.7,
            radius: 0.1,
            up: true,
            down: false,
            left: false,
            right: true,
            walk_modifier: false,
        };
        let aim = AimInput {
            enabled: true,
            locked: true,
            anchor_x: 0.7,
            anchor_y: 0.5,
            sensitivity: 1.0,
            delta_x: 0.04,
            delta_y: -0.02,
            pan_radius_limit: 0.25,
        };
        let bindings = vec![DiscreteBindingInput {
            id: 1,
            x: 0.9,
            y: 0.8,
            hold_mode: true,
            pressed: true,
        }];

        let events = core.step(
            &dpad,
            &aim,
            true,
            (0.85, 0.72),
            false,
            (0.91, 0.48),
            &bindings,
            &[],
            0,
            (0.5, 0.5),
        );

        let down_ids: Vec<u8> = events
            .iter()
            .filter_map(|e| match e {
                AndroidInputEvent::TouchDown { pointer_id, .. } => Some(*pointer_id),
                _ => None,
            })
            .collect();
        // Dpad, Bind#1, MouseAim, and Fire each hold distinct pointer IDs simultaneously
        assert_eq!(down_ids.len(), 4);
        assert_eq!(core.pool.active_summary().len(), 4);
    }

    #[test]
    fn dpad_clamps_diagonal_and_walk_modifier() {
        let mut core = XtMapperCore::new();
        let dpad = DpadInput {
            enabled: true,
            center_x: 0.2,
            center_y: 0.7,
            radius: 0.1,
            up: true,
            down: false,
            left: false,
            right: true,
            walk_modifier: true,
        };
        let aim = AimInput {
            enabled: false,
            locked: false,
            anchor_x: 0.7,
            anchor_y: 0.5,
            sensitivity: 1.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pan_radius_limit: 0.25,
        };
        let events = core.step(
            &dpad,
            &aim,
            false,
            (0.85, 0.72),
            false,
            (0.91, 0.48),
            &[],
            &[],
            0,
            (0.5, 0.5),
        );
        let mv = events.iter().find_map(|e| match *e {
            AndroidInputEvent::TouchMove { x, y, .. } => Some((x, y)),
            _ => None,
        });
        let (x, y) = mv.expect("expected TouchMove");
        let dist = ((x - 0.2).powi(2) + (y - 0.7).powi(2)).sqrt();
        assert!((dist - 0.055).abs() < 0.002);
    }

    #[test]
    fn mouse_aim_edge_reset_reanchors_cleanly() {
        let mut core = XtMapperCore::new();
        let dpad = DpadInput {
            enabled: false,
            center_x: 0.2,
            center_y: 0.7,
            radius: 0.1,
            up: false,
            down: false,
            left: false,
            right: false,
            walk_modifier: false,
        };
        let aim = AimInput {
            enabled: true,
            locked: true,
            anchor_x: 0.7,
            anchor_y: 0.5,
            sensitivity: 1.0,
            delta_x: 0.30, // Exceeds pan_radius_limit 0.20
            delta_y: 0.0,
            pan_radius_limit: 0.20,
        };
        let events = core.step(
            &dpad,
            &aim,
            false,
            (0.85, 0.72),
            false,
            (0.91, 0.48),
            &[],
            &[],
            0,
            (0.5, 0.5),
        );
        // Should emit Down -> Up (at edge) -> Down (re-anchored) -> Move
        assert!(events.iter().any(|e| matches!(e, AndroidInputEvent::TouchUp { .. })));
        assert!(events.iter().filter(|e| matches!(e, AndroidInputEvent::TouchDown { .. })).count() >= 2);
    }
}
