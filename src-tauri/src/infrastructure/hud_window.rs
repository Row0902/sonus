//! HUD window presentation: when it is on screen, where it lands, and that it never takes input.
//!
//! The decision and the arithmetic are pure functions with tests; only the window calls are not.

use serde::Deserialize;
use tauri::{AppHandle, Listener as _, Manager as _, PhysicalPosition, WebviewWindow};

use crate::domain::dictation::DictationState;

/// Distance between the top of the work area and the HUD, in physical pixels.
pub const TOP_MARGIN_PX: i32 = 24;

/// A monitor's usable rectangle, without the taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    /// Left edge in physical pixels.
    pub left: i32,
    /// Top edge in physical pixels.
    pub top: i32,
    /// Usable width.
    pub width: u32,
    /// Usable height.
    pub height: u32,
}

/// The outer size of the window being placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    /// Window width.
    pub width: u32,
    /// Window height.
    pub height: u32,
}

/// Where the HUD belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudPlacement {
    /// Left edge in physical pixels.
    pub x: i32,
    /// Top edge in physical pixels.
    pub y: i32,
}

/// Centers the HUD horizontally and keeps it just below the top of the work area.
///
/// A window wider than the work area starts at its left edge instead of going negative, so the
/// HUD can never be partly unreachable off-screen.
#[must_use]
pub fn top_centered_in(work_area: WorkArea, window: WindowSize) -> HudPlacement {
    let spare = work_area.width.saturating_sub(window.width) as i32;
    HudPlacement {
        x: work_area.left + (spare / 2).max(0),
        y: work_area.top + TOP_MARGIN_PX.min(work_area.height as i32 / 2),
    }
}

/// Decides whether the HUD belongs on screen for a dictation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudPolicy {
    keep_visible_when_idle: bool,
}

impl HudPolicy {
    /// Builds a policy from the "show the HUD at rest" preference.
    #[must_use]
    pub const fn new(keep_visible_when_idle: bool) -> Self {
        Self {
            keep_visible_when_idle,
        }
    }

    /// The policy in force until the settings store can answer.
    #[must_use]
    pub const fn hides_at_rest() -> Self {
        Self::new(false)
    }

    /// Reports whether the HUD is on screen in this state.
    #[must_use]
    pub const fn is_visible_for(self, state: DictationState) -> bool {
        match state {
            DictationState::Idle => self.keep_visible_when_idle,
            DictationState::Listening
            | DictationState::Transcribing
            | DictationState::Inserted
            | DictationState::Error => true,
        }
    }
}

/// The `dictation://state` payload, as the frontend already receives it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DictationStatePayload {
    state: DictationState,
}

/// Drives the HUD window from dictation state changes.
#[derive(Debug, Clone)]
pub struct HudWindow {
    app: AppHandle,
    policy: HudPolicy,
}

impl HudWindow {
    /// Binds the presenter to an application handle.
    #[must_use]
    pub fn new(app: AppHandle, policy: HudPolicy) -> Self {
        Self { app, policy }
    }

    /// Applies a state: hides at rest unless the preference keeps it up, otherwise places and shows it.
    ///
    /// A missing HUD window is not an error: the application still works with the main window only.
    pub fn apply_state(&self, state: DictationState) {
        let Some(hud) = self.app.get_webview_window("hud") else {
            tracing::warn!("the hud window is not declared");
            return;
        };

        if !self.policy.is_visible_for(state) {
            if let Err(error) = hud.hide() {
                tracing::warn!(%error, "cannot hide the hud");
            }
            return;
        }

        self.place_at_top_center(&hud);
        if let Err(error) = hud.set_ignore_cursor_events(true) {
            tracing::warn!(%error, "the hud cannot ignore the cursor");
        }
        if let Err(error) = hud.show() {
            tracing::warn!(%error, "cannot show the hud");
        }
    }

    /// Moves the HUD to the top centre of the monitor it is on, falling back to the primary one.
    fn place_at_top_center(&self, hud: &WebviewWindow) {
        let monitor = match hud.current_monitor() {
            Ok(Some(monitor)) => Some(monitor),
            _ => self.app.primary_monitor().ok().flatten(),
        };
        let Some(monitor) = monitor else {
            tracing::warn!("no monitor reported; the hud keeps its position");
            return;
        };

        let area = monitor.work_area();
        let work_area = WorkArea {
            left: area.position.x,
            top: area.position.y,
            width: area.size.width,
            height: area.size.height,
        };
        let size = match hud.outer_size() {
            Ok(size) => size,
            Err(error) => {
                tracing::warn!(%error, "cannot read the hud size");
                return;
            }
        };
        let placement = top_centered_in(
            work_area,
            WindowSize {
                width: size.width,
                height: size.height,
            },
        );

        if let Err(error) = hud.set_position(PhysicalPosition::new(placement.x, placement.y)) {
            tracing::warn!(%error, "cannot position the hud");
        }
    }

    /// Subscribes the HUD to every future dictation state change.
    pub fn follow_dictation_state(&self) {
        let hud = self.clone();
        self.app.listen_any(
            "dictation://state",
            move |event| match serde_json::from_str::<DictationStatePayload>(event.payload()) {
                Ok(payload) => hud.apply_state(payload.state),
                Err(error) => {
                    tracing::warn!(%error, "the hud ignored an unreadable state event");
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work_area() -> WorkArea {
        WorkArea {
            left: 0,
            top: 0,
            width: 1_920,
            height: 1_040,
        }
    }

    #[test]
    fn the_hud_is_centered_horizontally_and_kept_below_the_top_edge() {
        let placement = top_centered_in(
            work_area(),
            WindowSize {
                width: 480,
                height: 132,
            },
        );

        assert_eq!(placement.x, 720, "(1920 - 480) / 2");
        assert_eq!(placement.y, TOP_MARGIN_PX);
    }

    #[test]
    fn a_secondary_monitor_offsets_the_hud_with_its_origin() {
        let second = WorkArea {
            left: 1_920,
            top: -200,
            width: 1_280,
            height: 1_024,
        };

        let placement = top_centered_in(
            second,
            WindowSize {
                width: 480,
                height: 132,
            },
        );

        assert_eq!(placement.x, 1_920 + (1_280 - 480) / 2);
        assert_eq!(placement.y, -200 + TOP_MARGIN_PX);
    }

    #[test]
    fn a_window_wider_than_the_work_area_starts_at_its_left_edge() {
        let narrow = WorkArea {
            left: 100,
            top: 0,
            width: 320,
            height: 600,
        };

        let placement = top_centered_in(
            narrow,
            WindowSize {
                width: 480,
                height: 132,
            },
        );

        assert_eq!(placement.x, 100);
    }

    #[test]
    fn the_top_margin_never_exceeds_half_the_work_area() {
        let short = WorkArea {
            left: 0,
            top: 0,
            width: 1_920,
            height: 32,
        };

        let placement = top_centered_in(
            short,
            WindowSize {
                width: 480,
                height: 132,
            },
        );

        assert_eq!(placement.y, 16);
    }

    #[test]
    fn a_hiding_policy_keeps_the_hud_off_screen_at_rest() {
        let policy = HudPolicy::hides_at_rest();
        assert!(!policy.is_visible_for(DictationState::Idle));
        assert!(policy.is_visible_for(DictationState::Listening));
        assert!(policy.is_visible_for(DictationState::Transcribing));
        assert!(policy.is_visible_for(DictationState::Inserted));
        assert!(policy.is_visible_for(DictationState::Error));
    }

    #[test]
    fn a_keeping_policy_leaves_the_hud_up_at_rest() {
        let policy = HudPolicy::new(true);
        assert!(policy.is_visible_for(DictationState::Idle));
    }
}
