//! Split-screen `ViewManager`, synthetic input handling, Celestia keyboard/mouse
//! navigation shortcuts, and `Enter` object autocomplete (`FR-042`, `US-S11-01`).

use alestia_engine::{Simulation, UniversalCoord, complete_names};
use glam::{DQuat, DVec3};

/// Direction along which a viewport pane is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SplitDirection {
    /// Split left/right (vertical divider).
    Vertical,
    /// Split top/bottom (horizontal divider).
    Horizontal,
}

/// Normalized viewport rectangle in `[0.0, 1.0]^2` screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect {
    /// Left X coordinate in `[0.0, 1.0]`.
    pub x: f32,
    /// Top Y coordinate in `[0.0, 1.0]`.
    pub y: f32,
    /// Width in `(0.0, 1.0]`.
    pub width: f32,
    /// Height in `(0.0, 1.0]`.
    pub height: f32,
}

/// Individual camera viewport pane managed by [`ViewManager`].
#[derive(Clone, Debug, PartialEq)]
pub struct ViewPane {
    /// Stable pane identifier.
    pub id: u32,
    /// Normalized screen rectangle.
    pub rect: ViewportRect,
    /// Currently selected object name in this view.
    pub selected_object: Option<String>,
    /// Whether this view is actively tracking its selection (`T` shortcut).
    pub tracking: bool,
}

/// Split-screen multi-viewport layout manager matching Celestia's `ViewManager`.
#[derive(Clone, Debug)]
pub struct ViewManager {
    panes: Vec<ViewPane>,
    active_index: usize,
    next_id: u32,
    borders_visible: bool,
}

impl Default for ViewManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewManager {
    /// Create a single full-screen viewport pane.
    #[must_use]
    pub fn new() -> Self {
        Self {
            panes: vec![ViewPane {
                id: 1,
                rect: ViewportRect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                selected_object: Some(String::from("Sol/Earth")),
                tracking: false,
            }],
            active_index: 0,
            next_id: 2,
            borders_visible: true,
        }
    }

    /// Borrow all open viewport panes.
    #[must_use]
    pub fn panes(&self) -> &[ViewPane] {
        &self.panes
    }

    /// Index of the active viewport pane.
    #[must_use]
    pub const fn active_index(&self) -> usize {
        self.active_index
    }

    /// Borrow the active viewport pane.
    #[must_use]
    pub fn active_pane(&self) -> &ViewPane {
        &self.panes[self.active_index]
    }

    /// Mutably borrow the active viewport pane.
    #[must_use]
    pub fn active_pane_mut(&mut self) -> &mut ViewPane {
        &mut self.panes[self.active_index]
    }

    /// Whether pane border dividers are visible.
    #[must_use]
    pub const fn borders_visible(&self) -> bool {
        self.borders_visible
    }

    /// Toggle or set pane border divider visibility.
    pub const fn set_borders_visible(&mut self, visible: bool) {
        self.borders_visible = visible;
    }

    /// Split the currently active pane along `direction` at `fraction` (`0.1..=0.9`),
    /// returning the new pane's ID.
    pub fn split_active(&mut self, direction: SplitDirection, fraction: f32) -> u32 {
        let f = fraction.clamp(0.1, 0.9);
        let cur = self.panes[self.active_index].clone();
        let (r1, r2) = match direction {
            SplitDirection::Vertical => (
                ViewportRect {
                    x: cur.rect.x,
                    y: cur.rect.y,
                    width: cur.rect.width * f,
                    height: cur.rect.height,
                },
                ViewportRect {
                    x: cur.rect.x + cur.rect.width * f,
                    y: cur.rect.y,
                    width: cur.rect.width * (1.0 - f),
                    height: cur.rect.height,
                },
            ),
            SplitDirection::Horizontal => (
                ViewportRect {
                    x: cur.rect.x,
                    y: cur.rect.y,
                    width: cur.rect.width,
                    height: cur.rect.height * f,
                },
                ViewportRect {
                    x: cur.rect.x,
                    y: cur.rect.y + cur.rect.height * f,
                    width: cur.rect.width,
                    height: cur.rect.height * (1.0 - f),
                },
            ),
        };

        self.panes[self.active_index].rect = r1;
        let new_id = self.next_id;
        self.next_id += 1;
        self.panes.push(ViewPane {
            id: new_id,
            rect: r2,
            selected_object: cur.selected_object,
            tracking: cur.tracking,
        });
        new_id
    }

    /// Cycle focus to the next viewport pane (`Tab`).
    pub const fn cycle_active(&mut self) {
        if !self.panes.is_empty() {
            self.active_index = (self.active_index + 1) % self.panes.len();
        }
    }

    /// Close the active viewport pane (`Delete`), keeping at least one pane open.
    pub fn delete_active(&mut self) {
        if self.panes.len() <= 1 {
            return;
        }
        self.panes.remove(self.active_index);
        if self.active_index >= self.panes.len() {
            self.active_index = self.panes.len() - 1;
        }
        if self.panes.len() == 1 {
            self.panes[0].rect = ViewportRect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            };
        }
    }

    /// Collapse all split views back to a single full-screen pane (`Ctrl+D`).
    pub fn single_view(&mut self) {
        let mut active = self.panes[self.active_index].clone();
        active.rect = ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        self.panes.clear();
        self.panes.push(active);
        self.active_index = 0;
    }
}

/// Platform-independent key codes for synthetic input testing (`US-S11-01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// `G` — Go to selected object.
    KeyG,
    /// `C` — Center selected object.
    KeyC,
    /// `F` — Follow selected object (ecliptic frame).
    KeyF,
    /// `Y` — Sync orbit (`BodyFixed` frame).
    KeyY,
    /// `T` — Toggle target tracking.
    KeyT,
    /// `Space` — Pause / resume simulation clock.
    Space,
    /// `J` — Reverse simulation time direction.
    KeyJ,
    /// `K` — Slow down time rate by 10x.
    KeyK,
    /// `L` — Speed up time rate by 10x.
    KeyL,
    /// `\` — Reset time rate to `1.0x`.
    Backslash,
    /// `R` — Split view vertically (with `Ctrl`).
    KeyR,
    /// `U` — Split view horizontally (with `Ctrl`).
    KeyU,
    /// `D` — Collapse to single view (with `Ctrl`).
    KeyD,
    /// `Tab` — Cycle active split view (or accept autocomplete completion).
    Tab,
    /// `Delete` — Close active split view.
    Delete,
    /// `Enter` — Open or confirm object autocomplete entry bar.
    Enter,
    /// `Escape` — Cancel active `Goto` travel or object entry.
    Escape,
    /// `Backspace` — Erase last character in autocomplete bar.
    Backspace,
}

/// Keyboard modifier flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    /// Control key held.
    pub ctrl: bool,
    /// Shift key held.
    pub shift: bool,
    /// Alt key held.
    pub alt: bool,
}

/// Synthetic desktop input event handled by [`AppNavigationController`].
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// Key press with modifiers.
    KeyDown {
        /// Logical key pressed.
        key: KeyCode,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// Unicode character typed into the `Enter` autocomplete bar.
    TextChar(char),
    /// Right-mouse drag orbiting the camera by `(dx_px, dy_px)`.
    RightDrag {
        /// Horizontal pixel delta.
        dx_px: f32,
        /// Vertical pixel delta.
        dy_px: f32,
    },
    /// Scroll wheel zoom delta (`> 0` zooms closer, `< 0` zooms out).
    MouseWheel {
        /// Scroll wheel steps.
        delta_lines: f32,
    },
}

/// Interactive desktop navigation, shortcut, and `Enter` autocomplete controller (`US-S11-01`).
#[derive(Clone, Debug)]
pub struct AppNavigationController {
    /// Managed split-screen views.
    pub views: ViewManager,
    /// Known object catalog names for `Enter` autocomplete.
    pub catalog_names: Vec<String>,
    /// Whether the `Enter` object-entry autocomplete bar is currently open.
    pub entry_active: bool,
    /// Current text typed in the autocomplete bar.
    pub entry_buffer: String,
    /// Current natural-sorted completion candidates.
    pub completions: Vec<String>,
    /// Last dispatched action description for diagnostics/UI feedback.
    pub last_action: String,
}

impl AppNavigationController {
    /// Construct a navigation controller seeded with `catalog_names`.
    #[must_use]
    pub fn new(catalog_names: Vec<String>) -> Self {
        Self {
            views: ViewManager::new(),
            catalog_names,
            entry_active: false,
            entry_buffer: String::new(),
            completions: Vec::new(),
            last_action: String::new(),
        }
    }

    /// Process one synthetic [`InputEvent`] against `simulation` and target `target_pos`/`target_radius_km`.
    pub fn handle_event(
        &mut self,
        event: &InputEvent,
        simulation: &mut Simulation,
        target_pos: UniversalCoord,
        target_radius_km: f64,
    ) {
        match event {
            InputEvent::TextChar(ch) if self.entry_active && !ch.is_control() => {
                self.entry_buffer.push(*ch);
                self.refresh_completions();
            }
            InputEvent::KeyDown { key, modifiers } => {
                self.handle_key(*key, *modifiers, simulation, target_pos, target_radius_km);
            }
            InputEvent::RightDrag { dx_px, dy_px } => {
                let yaw = f64::from(*dx_px) * 0.005;
                let pitch = f64::from(*dy_px) * 0.005;
                let q = simulation.observer().orientation();
                let rot = DQuat::from_rotation_y(yaw) * DQuat::from_rotation_x(pitch);
                simulation
                    .observer_mut()
                    .set_orientation((rot * q).normalize());
                self.last_action = String::from("orbit_drag");
            }
            InputEvent::MouseWheel { delta_lines } => {
                let cur = simulation.observer().position();
                let delta = cur.offset_from_km(target_pos);
                let factor = (1.0 - f64::from(*delta_lines) * 0.1).clamp(0.2, 5.0);
                let new_dist = (delta.length() * factor).max(target_radius_km * 1.05);
                let dir = delta.try_normalize().unwrap_or(DVec3::Z);
                simulation
                    .observer_mut()
                    .set_position(target_pos.offset_km(dir * new_dist));
                self.last_action = String::from("wheel_zoom");
            }
            InputEvent::TextChar(_) => {}
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "central keyboard shortcut dispatcher covering all standard Celestia key bindings"
    )]
    fn handle_key(
        &mut self,
        key: KeyCode,
        mods: Modifiers,
        simulation: &mut Simulation,
        target_pos: UniversalCoord,
        target_radius_km: f64,
    ) {
        // When the Enter object-entry prompt is open, handle editing/confirmation first.
        if self.entry_active {
            match key {
                KeyCode::Enter => {
                    let chosen = self.completions.first().cloned().or_else(|| {
                        (!self.entry_buffer.is_empty()).then(|| self.entry_buffer.clone())
                    });
                    if let Some(name) = chosen {
                        self.views.active_pane_mut().selected_object = Some(name.clone());
                        self.last_action = format!("select:{name}");
                    }
                    self.entry_active = false;
                    self.entry_buffer.clear();
                    self.completions.clear();
                }
                KeyCode::Escape => {
                    self.entry_active = false;
                    self.entry_buffer.clear();
                    self.completions.clear();
                    self.last_action = String::from("entry_cancelled");
                }
                KeyCode::Backspace => {
                    self.entry_buffer.pop();
                    self.refresh_completions();
                }
                KeyCode::Tab => {
                    if let Some(first) = self.completions.first().cloned() {
                        self.entry_buffer = first;
                        self.refresh_completions();
                    }
                }
                _ => {}
            }
            return;
        }

        match (key, mods.ctrl) {
            (KeyCode::Enter, false) => {
                self.entry_active = true;
                self.entry_buffer.clear();
                self.refresh_completions();
                self.last_action = String::from("entry_opened");
            }
            (KeyCode::KeyG, false) => {
                let dest = target_pos.offset_km(DVec3::new(0.0, 0.0, target_radius_km * 5.0));
                let orient = simulation.observer().orientation();
                simulation.observer_mut().start_goto(dest, orient, 5.0);
                self.last_action = String::from("goto");
            }
            (KeyCode::KeyC, false) => {
                let obs_pos = simulation.observer().position();
                let dir = target_pos
                    .offset_from_km(obs_pos)
                    .try_normalize()
                    .unwrap_or(-DVec3::Z);
                let q = DQuat::from_rotation_arc(-DVec3::Z, dir);
                simulation.observer_mut().start_goto(obs_pos, q, 1.0);
                self.last_action = String::from("center");
            }
            (KeyCode::KeyF, false) => {
                let name = self
                    .views
                    .active_pane()
                    .selected_object
                    .clone()
                    .unwrap_or_else(|| String::from("Sol/Earth"));
                simulation.observer_mut().follow(name, target_pos);
                self.last_action = String::from("follow");
            }
            (KeyCode::KeyY, false) => {
                let name = self
                    .views
                    .active_pane()
                    .selected_object
                    .clone()
                    .unwrap_or_else(|| String::from("Sol/Earth"));
                simulation
                    .observer_mut()
                    .sync_orbit(name, target_pos, DQuat::IDENTITY);
                self.last_action = String::from("sync_orbit");
            }
            (KeyCode::KeyT, false) => {
                let pane = self.views.active_pane_mut();
                pane.tracking = !pane.tracking;
                self.last_action = String::from("toggle_track");
            }
            (KeyCode::Space, false) => {
                let next = !simulation.is_paused();
                simulation.set_paused(next);
                self.last_action = String::from("toggle_pause");
            }
            (KeyCode::KeyJ, false) => {
                simulation.reverse_time();
                self.last_action = String::from("reverse_time");
            }
            (KeyCode::KeyK, false) => {
                let rate = simulation.time_scale();
                simulation.set_time_scale(rate * 0.1);
                self.last_action = String::from("slower_time");
            }
            (KeyCode::KeyL, false) => {
                let rate = simulation.time_scale();
                let next = if rate.abs() < 1.0e-9 {
                    1.0
                } else {
                    rate * 10.0
                };
                simulation.set_time_scale(next);
                self.last_action = String::from("faster_time");
            }
            (KeyCode::Backslash, false) => {
                simulation.set_time_scale(1.0);
                self.last_action = String::from("reset_time_rate");
            }
            (KeyCode::KeyR, true) => {
                self.views.split_active(SplitDirection::Vertical, 0.5);
                self.last_action = String::from("split_vertical");
            }
            (KeyCode::KeyU, true) => {
                self.views.split_active(SplitDirection::Horizontal, 0.5);
                self.last_action = String::from("split_horizontal");
            }
            (KeyCode::KeyD, true) => {
                self.views.single_view();
                self.last_action = String::from("single_view");
            }
            (KeyCode::Tab, false) => {
                self.views.cycle_active();
                self.last_action = String::from("cycle_view");
            }
            (KeyCode::Delete, false) => {
                self.views.delete_active();
                self.last_action = String::from("delete_view");
            }
            (KeyCode::Escape, false) => {
                simulation.observer_mut().cancel_goto();
                self.views.active_pane_mut().tracking = false;
                self.last_action = String::from("cancel");
            }
            _ => {}
        }
    }

    fn refresh_completions(&mut self) {
        let refs = self.catalog_names.iter().map(String::as_str);
        self.completions = complete_names(refs, &self.entry_buffer, 12);
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::J2000;
    use alestia_engine::CoordinateSystem;

    use super::*;

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "integration test exercising Celestia shortcuts, split views, and Enter autocomplete"
    )]
    fn celestia_shortcuts_split_views_and_enter_autocomplete_work_via_synthetic_events() {
        let mut sim = Simulation::new(J2000);
        let earth = UniversalCoord::from_au(DVec3::new(1.0, 0.0, 0.0));
        let mut ctrl = AppNavigationController::new(vec![
            String::from("Mars"),
            String::from("Mercury"),
            String::from("M 31"),
            String::from("M 2"),
            String::from("M 10"),
        ]);

        // G: Goto
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::KeyG,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!(sim.observer().is_traveling());

        // C: Center, F: Follow, T: Track
        for key in [KeyCode::KeyC, KeyCode::KeyF, KeyCode::KeyT] {
            ctrl.handle_event(
                &InputEvent::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                },
                &mut sim,
                earth,
                6378.0,
            );
        }
        assert_eq!(sim.observer().frame().coord_sys, CoordinateSystem::Ecliptic);
        assert!(ctrl.views.active_pane().tracking);

        // Space: Pause, L: 10x faster, K: 10x slower, J: Reverse
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::Space,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!(sim.is_paused());

        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::KeyL,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!((sim.time_scale() - 10.0).abs() < 1.0e-6);

        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::KeyK,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!((sim.time_scale() - 1.0).abs() < 1.0e-6);

        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::KeyJ,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!((sim.time_scale() + 1.0).abs() < 1.0e-6);

        // Split views (Ctrl+R), cycle (Tab), delete (Delete)
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::KeyR,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert_eq!(ctrl.views.panes().len(), 2);
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::Tab,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert_eq!(ctrl.views.active_index(), 1);
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::Delete,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert_eq!(ctrl.views.panes().len(), 1);

        // Enter autocomplete ("M " -> natural sort puts "M 2" before "M 10" and "M 31")
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::Enter,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!(ctrl.entry_active);
        ctrl.handle_event(&InputEvent::TextChar('M'), &mut sim, earth, 6378.0);
        ctrl.handle_event(&InputEvent::TextChar(' '), &mut sim, earth, 6378.0);
        assert_eq!(ctrl.completions, vec!["M 2", "M 10", "M 31"]);
        ctrl.handle_event(
            &InputEvent::KeyDown {
                key: KeyCode::Enter,
                modifiers: Modifiers::default(),
            },
            &mut sim,
            earth,
            6378.0,
        );
        assert!(!ctrl.entry_active);
        assert_eq!(
            ctrl.views.active_pane().selected_object.as_deref(),
            Some("M 2")
        );
    }
}
