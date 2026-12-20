use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const CURRENT_CONFIG_VERSION: u32 = 3;

/// Accepted range for `telemetry_interval_ms` (single source of truth; the
/// settings UI and reload paths clamp through these).
pub const TELEMETRY_INTERVAL_MIN_MS: u64 = 250;
pub const TELEMETRY_INTERVAL_MAX_MS: u64 = 60_000;

/// Hard ceiling for hand-edited window sizes.
const MAX_WINDOW_DIMENSION: f32 = 16_384.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    #[default]
    Windowed,
    Borderless,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ClockFormat {
    H12,
    #[default]
    H24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LauncherKind {
    #[default]
    App,
    Url,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetKind {
    Clock,
    Volume,
    Telemetry,
    Visualizer,
    Launcher,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 5] = [
        WidgetKind::Clock,
        WidgetKind::Volume,
        WidgetKind::Telemetry,
        WidgetKind::Visualizer,
        WidgetKind::Launcher,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            WidgetKind::Clock => "Clock",
            WidgetKind::Volume => "Volume & Audio",
            WidgetKind::Telemetry => "CPU, RAM & GPU",
            WidgetKind::Visualizer => "Visualizer",
            WidgetKind::Launcher => "Applications",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropTarget {
    NewColumn(usize),
    InsertInColumn { col: usize, order: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetSlot {
    pub kind: WidgetKind,
    pub column: usize,
    pub order: usize,
    #[serde(default = "default_height_weight")]
    pub height_weight: f32,
}

fn default_height_weight() -> f32 {
    50.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardLayout {
    #[serde(default = "default_column_weights")]
    pub column_weights: Vec<f32>,
    #[serde(default = "default_widgets")]
    pub widgets: Vec<WidgetSlot>,
}

fn default_column_weights() -> Vec<f32> {
    vec![35.0, 31.0, 34.0]
}

fn default_widgets() -> Vec<WidgetSlot> {
    vec![
        WidgetSlot {
            kind: WidgetKind::Clock,
            column: 0,
            order: 0,
            height_weight: 41.0,
        },
        WidgetSlot {
            kind: WidgetKind::Volume,
            column: 0,
            order: 1,
            height_weight: 59.0,
        },
        WidgetSlot {
            kind: WidgetKind::Telemetry,
            column: 1,
            order: 0,
            height_weight: 62.0,
        },
        WidgetSlot {
            kind: WidgetKind::Visualizer,
            column: 1,
            order: 1,
            height_weight: 38.0,
        },
        WidgetSlot {
            kind: WidgetKind::Launcher,
            column: 2,
            order: 0,
            height_weight: 100.0,
        },
    ]
}

impl Default for DashboardLayout {
    fn default() -> Self {
        Self {
            column_weights: default_column_weights(),
            widgets: default_widgets(),
        }
    }
}

impl DashboardLayout {
    /// Ensures all 5 widgets exist once, column indices are dense `0..cols`,
    /// `order` indices are `0..rows`, and weights stay positive.
    pub fn normalize(&mut self) {
        let mut seen = HashSet::new();
        self.widgets.retain(|w| seen.insert(w.kind));

        for kind in WidgetKind::ALL {
            if !seen.contains(&kind) {
                let next_col = self
                    .widgets
                    .iter()
                    .map(|w| w.column.saturating_add(1))
                    .max()
                    .unwrap_or(0);
                self.widgets.push(WidgetSlot {
                    kind,
                    column: next_col,
                    order: 0,
                    height_weight: 100.0,
                });
            }
        }

        let mut grouped: BTreeMap<usize, Vec<WidgetSlot>> = BTreeMap::new();
        for mut w in self.widgets.drain(..) {
            if !w.height_weight.is_finite() || w.height_weight < 12.0 {
                w.height_weight = 50.0;
            }
            grouped.entry(w.column).or_default().push(w);
        }

        let mut new_weights = Vec::with_capacity(grouped.len());
        let mut new_widgets = Vec::with_capacity(WidgetKind::ALL.len());

        for (dense_col, (orig_col, mut list)) in grouped.into_iter().enumerate() {
            list.sort_by_key(|w| w.order);
            for (dense_order, w) in list.iter_mut().enumerate() {
                w.column = dense_col;
                w.order = dense_order;
            }
            let col_w = self
                .column_weights
                .get(orig_col)
                .copied()
                .filter(|w| w.is_finite() && *w >= 12.0)
                .unwrap_or(33.3);
            new_weights.push(col_w);
            new_widgets.extend(list);
        }

        self.column_weights = new_weights;
        self.widgets = new_widgets;
    }

    pub fn columns(&self) -> Vec<(usize, f32, Vec<&WidgetSlot>)> {
        let mut grouped: BTreeMap<usize, Vec<&WidgetSlot>> = BTreeMap::new();
        for slot in &self.widgets {
            grouped.entry(slot.column).or_default().push(slot);
        }
        grouped
            .into_iter()
            .map(|(col_idx, mut list)| {
                list.sort_by_key(|w| w.order);
                let weight = self
                    .column_weights
                    .get(col_idx)
                    .copied()
                    .unwrap_or(33.3)
                    .max(12.0);
                (col_idx, weight, list)
            })
            .collect()
    }

    pub fn can_move(&self, kind: WidgetKind, dir: MoveDirection) -> bool {
        let Some(slot) = self.widgets.iter().find(|w| w.kind == kind) else {
            return false;
        };
        let col_count = self.column_weights.len();
        let siblings: Vec<&WidgetSlot> = self
            .widgets
            .iter()
            .filter(|w| w.column == slot.column)
            .collect();

        match dir {
            MoveDirection::Up => slot.order > 0,
            MoveDirection::Down => slot.order + 1 < siblings.len(),
            MoveDirection::Left => slot.column > 0 || siblings.len() > 1,
            MoveDirection::Right => slot.column + 1 < col_count || siblings.len() > 1,
        }
    }

    pub fn move_widget(&mut self, kind: WidgetKind, dir: MoveDirection) {
        self.normalize();
        if !self.can_move(kind, dir) {
            return;
        }

        let Some(idx) = self.widgets.iter().position(|w| w.kind == kind) else {
            return;
        };
        let col = self.widgets[idx].column;
        let order = self.widgets[idx].order;
        let col_count = self.column_weights.len();
        let siblings_len = self.widgets.iter().filter(|w| w.column == col).count();

        match dir {
            MoveDirection::Up => {
                if let Some(prev_idx) = self
                    .widgets
                    .iter()
                    .position(|w| w.column == col && w.order == order - 1)
                {
                    self.widgets[idx].order = order - 1;
                    self.widgets[prev_idx].order = order;
                }
            }
            MoveDirection::Down => {
                if let Some(next_idx) = self
                    .widgets
                    .iter()
                    .position(|w| w.column == col && w.order == order + 1)
                {
                    self.widgets[idx].order = order + 1;
                    self.widgets[next_idx].order = order;
                }
            }
            MoveDirection::Left => {
                if col > 0 {
                    let target_col = col - 1;
                    let target_len = self
                        .widgets
                        .iter()
                        .filter(|w| w.column == target_col)
                        .count();
                    self.widgets[idx].column = target_col;
                    self.widgets[idx].order = target_len;
                    self.widgets[idx].height_weight = 50.0;
                } else if siblings_len > 1 {
                    // Split into a new leftmost column by shifting existing columns right.
                    for w in &mut self.widgets {
                        w.column += 1;
                    }
                    self.widgets[idx].column = 0;
                    self.widgets[idx].order = 0;
                    self.widgets[idx].height_weight = 100.0;
                    self.column_weights.insert(0, 30.0);
                }
            }
            MoveDirection::Right => {
                if col + 1 < col_count {
                    let target_col = col + 1;
                    let target_len = self
                        .widgets
                        .iter()
                        .filter(|w| w.column == target_col)
                        .count();
                    self.widgets[idx].column = target_col;
                    self.widgets[idx].order = target_len;
                    self.widgets[idx].height_weight = 50.0;
                } else if siblings_len > 1 {
                    // Split into a new rightmost column.
                    self.widgets[idx].column = col_count;
                    self.widgets[idx].order = 0;
                    self.widgets[idx].height_weight = 100.0;
                    self.column_weights.push(30.0);
                }
            }
        }

        self.normalize();
    }

    pub fn resize_columns(&mut self, left_col: usize, delta_weight: f32) {
        if left_col.saturating_add(1) >= self.column_weights.len() || !delta_weight.is_finite() {
            return;
        }
        let total_sum: f32 = self.column_weights.iter().sum();
        let min_weight = (total_sum * 0.14).max(10.0);
        let pair_total = self.column_weights[left_col] + self.column_weights[left_col + 1];
        if pair_total <= min_weight * 2.0 {
            return;
        }

        let new_left = (self.column_weights[left_col] + delta_weight)
            .clamp(min_weight, pair_total - min_weight);
        let new_right = pair_total - new_left;
        self.column_weights[left_col] = new_left;
        self.column_weights[left_col + 1] = new_right;
    }

    pub fn resize_rows(&mut self, col: usize, top_row: usize, delta_weight: f32) {
        if !delta_weight.is_finite() {
            return;
        }
        let mut indices: Vec<usize> = self
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| w.column == col)
            .map(|(i, _)| i)
            .collect();
        indices.sort_by_key(|&i| self.widgets[i].order);

        if top_row.saturating_add(1) >= indices.len() {
            return;
        }

        let total_sum: f32 = indices.iter().map(|&i| self.widgets[i].height_weight).sum();
        let min_weight = (total_sum * 0.16).max(12.0);
        let i_top = indices[top_row];
        let i_bot = indices[top_row + 1];
        let pair_total = self.widgets[i_top].height_weight + self.widgets[i_bot].height_weight;
        if pair_total <= min_weight * 2.0 {
            return;
        }

        let new_top = (self.widgets[i_top].height_weight + delta_weight)
            .clamp(min_weight, pair_total - min_weight);
        let new_bot = pair_total - new_top;
        self.widgets[i_top].height_weight = new_top;
        self.widgets[i_bot].height_weight = new_bot;
    }

    pub fn equalize_all_columns(&mut self) {
        self.normalize();
        let count = self.column_weights.len();
        if count == 0 {
            return;
        }
        let share = 100.0 / count as f32;
        for w in &mut self.column_weights {
            *w = share;
        }
    }

    pub fn equalize_column_rows(&mut self, col: usize) {
        self.normalize();
        let count = self.widgets.iter().filter(|w| w.column == col).count();
        if count == 0 {
            return;
        }
        let share = 100.0 / count as f32;
        for w in &mut self.widgets {
            if w.column == col {
                w.height_weight = share;
            }
        }
    }

    /// Moves `kind` to `target` (either inserting into a new column or stacking inside an existing column).
    pub fn drop_widget(&mut self, kind: WidgetKind, target: DropTarget) {
        self.normalize();
        let Some(src_idx) = self.widgets.iter().position(|w| w.kind == kind) else {
            return;
        };
        let src_col = self.widgets[src_idx].column;
        let src_order = self.widgets[src_idx].order;

        match target {
            DropTarget::NewColumn(insert_col) => {
                let siblings_in_src = self.widgets.iter().filter(|w| w.column == src_col).count();
                if siblings_in_src == 1 && (insert_col == src_col || insert_col == src_col + 1) {
                    return;
                }

                // Shift existing columns >= insert_col right by 1, and insert a weight slot
                for w in &mut self.widgets {
                    if w.column >= insert_col {
                        w.column += 1;
                    }
                }
                let idx_clamped = insert_col.min(self.column_weights.len());
                self.column_weights.insert(idx_clamped, 33.3);

                if let Some(pos) = self.widgets.iter().position(|w| w.kind == kind) {
                    self.widgets[pos].column = insert_col;
                    self.widgets[pos].order = 0;
                    self.widgets[pos].height_weight = 100.0;
                }
            }
            DropTarget::InsertInColumn { col, order } => {
                if src_col == col && (order == src_order || order == src_order + 1) {
                    return;
                }

                let mut target_order = order;
                if src_col == col && src_order < target_order {
                    target_order = target_order.saturating_sub(1);
                }

                // Renumber widgets in target column excluding `kind`
                let mut col_indices: Vec<usize> = self
                    .widgets
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.column == col && w.kind != kind)
                    .map(|(i, _)| i)
                    .collect();
                col_indices.sort_by_key(|&i| self.widgets[i].order);

                let insert_at = target_order.min(col_indices.len());
                for (pos, &w_idx) in col_indices.iter().enumerate() {
                    let mapped = if pos >= insert_at { pos + 1 } else { pos };
                    self.widgets[w_idx].order = mapped;
                }

                self.widgets[src_idx].column = col;
                self.widgets[src_idx].order = insert_at;
                self.widgets[src_idx].height_weight = 50.0;
            }
        }

        self.normalize();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherItem {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: LauncherKind,
    pub target: String,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default = "default_height")]
    pub height: f32,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
}

fn default_width() -> f32 {
    1920.0
}

fn default_height() -> f32 {
    540.0
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: default_width(),
            height: default_height(),
            fullscreen: false,
            display_mode: DisplayMode::Windowed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsWindowPlacement {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default = "default_settings_width")]
    pub width: f32,
    #[serde(default = "default_settings_height")]
    pub height: f32,
}

fn default_settings_width() -> f32 {
    880.0
}

fn default_settings_height() -> f32 {
    660.0
}

impl Default for SettingsWindowPlacement {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: default_settings_width(),
            height: default_settings_height(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub config_version: u32,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    /// Optional per-mode color overrides for the accent/background palette.
    /// Hand-edited in config.toml; absent or invalid colors fall back to the
    /// built-in palette. See `theme::resolve`.
    #[serde(default, skip_serializing_if = "ThemeCustomization::is_empty")]
    pub theme: ThemeCustomization,
    #[serde(default)]
    pub clock_format: ClockFormat,
    #[serde(default)]
    pub launch_at_startup: bool,
    #[serde(default = "default_frosted_glass")]
    pub frosted_glass: bool,
    /// How much the desktop shows through the dashboard canvas when
    /// Transparency Mode is on: 0 = opaque, 1 = fully see-through. The tint
    /// color is the resolved palette's Background color.
    #[serde(default = "default_background_transparency")]
    pub background_transparency: f32,
    /// Same, for widget cards, elevated surfaces and hover washes (tint =
    /// Card color).
    #[serde(default = "default_card_transparency")]
    pub card_transparency: f32,
    #[serde(default = "default_interval_ms")]
    pub telemetry_interval_ms: u64,
    #[serde(default)]
    pub window: WindowPlacement,
    #[serde(default)]
    pub settings_window: SettingsWindowPlacement,
    #[serde(default)]
    pub layout: DashboardLayout,
    #[serde(default = "default_launchers")]
    pub launchers: Vec<LauncherItem>,
}

/// Per-mode color overrides, expressed as `#RRGGBB` hex strings so the config
/// file stays hand-editable. `None` means "use the built-in palette color";
/// unparsable hex is also treated as unset by `theme::resolve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThemeOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// Unset when `accent` is set: hover/pressed are derived from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_hover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_pressed: Option<String>,
    /// Secondary (indigo) accent used by badges and decorative fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_secondary: Option<String>,
    /// Dashboard canvas behind all widgets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Widget card surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
    /// Raised surfaces: menus, popups, edit-overlay bars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevated: Option<String>,
    /// Hover wash behind rows and ghost buttons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    /// Hairlines, card outlines, input borders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_subtle: Option<String>,
    /// Emphasized borders and dividers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_strong: Option<String>,
    /// Primary text and headings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Labels and captions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_secondary: Option<String>,
    /// Hints, timestamps, footnotes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_muted: Option<String>,
    /// Positive states and OK indicators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<String>,
    /// Delete/remove buttons and error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub danger: Option<String>,
}

/// The `[theme]` config section: optional overrides per theme mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThemeCustomization {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<ThemeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ThemeOverrides>,
}

impl ThemeCustomization {
    pub fn overrides_for(&self, mode: ThemeMode) -> Option<&ThemeOverrides> {
        match mode {
            ThemeMode::Dark => self.dark.as_ref(),
            ThemeMode::Light => self.light.as_ref(),
        }
    }

    /// True when no overrides exist for either mode; used with
    /// `skip_serializing_if` so default configs stay free of a `[theme]` table.
    pub fn is_empty(&self) -> bool {
        self.dark.is_none() && self.light.is_none()
    }
}

fn default_interval_ms() -> u64 {
    5000
}

fn default_frosted_glass() -> bool {
    true
}

fn default_background_transparency() -> f32 {
    0.65
}

fn default_card_transparency() -> f32 {
    0.2
}

fn default_launchers() -> Vec<LauncherItem> {
    vec![
        LauncherItem {
            id: "terminal".to_string(),
            label: "Terminal".to_string(),
            kind: LauncherKind::App,
            target: "wt.exe".to_string(),
            args: None,
            badge: Some("TERM".to_string()),
            accent: Some("#3B82F6".to_string()),
        },
        LauncherItem {
            id: "browser".to_string(),
            label: "Browser".to_string(),
            kind: LauncherKind::Url,
            target: "https://google.com".to_string(),
            args: None,
            badge: Some("WEB".to_string()),
            accent: Some("#6366F1".to_string()),
        },
        LauncherItem {
            id: "taskmgr".to_string(),
            label: "Task Mgr".to_string(),
            kind: LauncherKind::App,
            target: "taskmgr.exe".to_string(),
            args: None,
            badge: Some("SYS".to_string()),
            accent: Some("#10B981".to_string()),
        },
        LauncherItem {
            id: "calc".to_string(),
            label: "Calculator".to_string(),
            kind: LauncherKind::App,
            target: "calc.exe".to_string(),
            args: None,
            badge: Some("CALC".to_string()),
            accent: Some("#F59E0B".to_string()),
        },
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            theme_mode: ThemeMode::Dark,
            theme: ThemeCustomization::default(),
            clock_format: ClockFormat::H24,
            launch_at_startup: false,
            frosted_glass: default_frosted_glass(),
            background_transparency: default_background_transparency(),
            card_transparency: default_card_transparency(),
            telemetry_interval_ms: default_interval_ms(),
            window: WindowPlacement::default(),
            settings_window: SettingsWindowPlacement::default(),
            layout: DashboardLayout::default(),
            launchers: default_launchers(),
        }
    }
}

fn sanitize_transparency(value: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        default
    }
}

fn sanitize_dim(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.min(MAX_WINDOW_DIMENSION)
    } else {
        default
    }
}

impl AppConfig {
    pub fn migrate_and_normalize(&mut self) -> bool {
        // A config from a newer binary: load the fields we know, apply no
        // migrations, and never report a change (so startup won't rewrite it
        // and silently drop future fields). The version-agnostic sanitizers
        // below (finite/clamp/dedupe) still run in-memory so a hand-edited or
        // downgraded file can't feed NaN/huge values into the UI; they just
        // aren't persisted until some later user-triggered save — accepted
        // residual for a personal app.
        let future_version = self.config_version > CURRENT_CONFIG_VERSION;
        if future_version {
            crate::app_log::log_line(&format!(
                "config version {} is newer than supported {}; loading known fields without migration",
                self.config_version, CURRENT_CONFIG_VERSION
            ));
        }
        let mut changed = false;
        if !future_version && self.config_version < 1 {
            if self.telemetry_interval_ms == 1000 {
                self.telemetry_interval_ms = default_interval_ms();
            }
            changed = true;
        }
        if !future_version && self.config_version < 2 {
            if self.window.fullscreen && self.window.display_mode == DisplayMode::Windowed {
                self.window.display_mode = DisplayMode::Borderless;
            }
            changed = true;
        }
        if !future_version && self.config_version < 3 {
            let has_visualizer = self
                .layout
                .widgets
                .iter()
                .any(|w| w.kind == WidgetKind::Visualizer);
            if !has_visualizer {
                if let Some(tel_idx) = self
                    .layout
                    .widgets
                    .iter()
                    .position(|w| w.kind == WidgetKind::Telemetry)
                {
                    let tel_col = self.layout.widgets[tel_idx].column;
                    let tel_order = self.layout.widgets[tel_idx].order;
                    let orig_h = self.layout.widgets[tel_idx].height_weight;
                    let tel_h = (orig_h * 0.62).max(12.0);
                    let vis_h = (orig_h - tel_h).max(12.0);
                    self.layout.widgets[tel_idx].height_weight = tel_h;

                    for w in &mut self.layout.widgets {
                        if w.column == tel_col && w.order > tel_order {
                            w.order += 1;
                        }
                    }

                    self.layout.widgets.push(WidgetSlot {
                        kind: WidgetKind::Visualizer,
                        column: tel_col,
                        order: tel_order + 1,
                        height_weight: vis_h,
                    });
                }
            }
            self.config_version = self.config_version.max(3);
            changed = true;
        }
        // Clamp hand-edited transparency values into range; report the change
        // so the normalized values are persisted. `clamp(NaN)` is NaN, so
        // non-finite values (hand-edited `nan` in TOML) fall back to defaults.
        let bg = sanitize_transparency(
            self.background_transparency,
            default_background_transparency(),
        );
        if bg != self.background_transparency {
            self.background_transparency = bg;
            changed = true;
        }
        let card = sanitize_transparency(self.card_transparency, default_card_transparency());
        if card != self.card_transparency {
            self.card_transparency = card;
            changed = true;
        }
        let clamped_interval = self
            .telemetry_interval_ms
            .clamp(TELEMETRY_INTERVAL_MIN_MS, TELEMETRY_INTERVAL_MAX_MS);
        if clamped_interval != self.telemetry_interval_ms {
            self.telemetry_interval_ms = clamped_interval;
            changed = true;
        }
        // Window sizes: non-finite or non-positive hand-edits fall back to the
        // struct defaults; finite-huge values are clamped to a sane ceiling.
        let dims = [
            (
                sanitize_dim(self.window.width, default_width()),
                &mut self.window.width,
            ),
            (
                sanitize_dim(self.window.height, default_height()),
                &mut self.window.height,
            ),
            (
                sanitize_dim(self.settings_window.width, default_settings_width()),
                &mut self.settings_window.width,
            ),
            (
                sanitize_dim(self.settings_window.height, default_settings_height()),
                &mut self.settings_window.height,
            ),
        ];
        for (sanitized, slot) in dims {
            if sanitized != *slot {
                *slot = sanitized;
                changed = true;
            }
        }
        // Launcher ids must be unique (settings expansion state is keyed by id):
        // regenerate empties/duplicates deterministically. Renames made here are
        // in-memory until the next save persists them.
        let mut seen_ids: HashSet<String> = HashSet::new();
        for (idx, item) in self.launchers.iter_mut().enumerate() {
            let base = if item.id.trim().is_empty() {
                format!("launcher-{}", idx + 1)
            } else {
                item.id.clone()
            };
            let mut candidate = base.clone();
            let mut suffix = 2;
            while seen_ids.contains(&candidate) {
                candidate = format!("{base}-{suffix}");
                suffix += 1;
            }
            if candidate != item.id {
                item.id.clone_from(&candidate);
                changed = true;
            }
            seen_ids.insert(candidate);
        }
        // Fold layout repairs into `changed` so they are persisted.
        let layout_before = self.layout.clone();
        self.layout.normalize();
        if self.layout != layout_before {
            changed = true;
        }
        // Future-version files are sanitized in-memory only: reporting a
        // change here would make startup rewrite (and truncate) them.
        changed && !future_version
    }
}

/// `%APPDATA%/xeneon-dashboard` (or `./xeneon-dashboard` when no config dir
/// is known). Single source for the config file and the logs directory.
pub fn config_base_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("xeneon-dashboard")
}

pub fn config_path() -> PathBuf {
    config_base_dir().join("config.toml")
}

#[cfg(test)]
pub fn load_config_from_path(path: &Path) -> Result<AppConfig, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read config '{}': {e}", path.display()))?;
    parse_config_str(&raw, path)
}

/// Parse + migrate from an already-read string. The watcher path reads the
/// file bytes once, hashes them, and parses from the same bytes — no second
/// read that could observe a different write.
pub fn parse_config_str(raw: &str, path: &Path) -> Result<AppConfig, String> {
    let mut cfg = toml::from_str::<AppConfig>(raw)
        .map_err(|e| format!("Failed to parse config '{}': {e}", path.display()))?;
    cfg.migrate_and_normalize();
    Ok(cfg)
}

/// In-process content hash (never persisted). Used by the config watcher to
/// tell its own writes apart from external edits.
pub fn hash_config_content(content: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    hasher.finish()
}

/// Load the config, creating defaults on first run. Returns a startup
/// warning when an existing file had to be backed up and discarded, so the
/// caller can surface it (release builds have no visible stderr), plus the
/// content hash of the bytes this process last wrote or loaded (`None` when
/// unknown, e.g. a corrupt file could not be backed up) so the caller can
/// seed the watcher's own-write detection without re-reading the file.
pub fn load_or_create_config() -> (AppConfig, PathBuf, Option<String>, Option<u64>) {
    let path = config_path();
    if path.exists() {
        let load_err = match fs::read_to_string(&path) {
            Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
                Ok(mut cfg) => {
                    let raw_hash = hash_config_content(&raw);
                    if cfg.migrate_and_normalize() {
                        match save_config(&cfg, &path) {
                            Ok(saved_hash) => return (cfg, path, None, Some(saved_hash)),
                            Err(err) => crate::app_log::log_line(&format!(
                                "config migration save failed for {}: {err}",
                                path.display()
                            )),
                        }
                    }
                    return (cfg, path, None, Some(raw_hash));
                }
                Err(err) => format!("parse error: {err}"),
            },
            Err(err) => format!("read error: {err}"),
        };
        crate::app_log::log_line(&format!("failed to load {}: {load_err}", path.display()));

        // The file exists but is unreadable or fails to parse. Never write over
        // user data (launchers, layout, window placement): preserve the original
        // as a timestamped .bak, then fall back to defaults. Without this, a
        // single typo in config.toml would silently wipe the user's config.
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
        let mut backup = path.with_extension(format!("toml.bak-{stamp}"));
        let mut suffix = 2;
        while backup.exists() {
            backup = path.with_extension(format!("toml.bak-{stamp}-{suffix}"));
            suffix += 1;
        }
        let warning = match fs::rename(&path, &backup) {
            Ok(()) => format!(
                "config.toml was unreadable ({load_err}); backed up to {} and started with defaults",
                backup.display()
            ),
            Err(err) => format!(
                "config.toml is unreadable ({load_err}) and could not be backed up ({err}); \
                 started with defaults WITHOUT overwriting it"
            ),
        };
        crate::app_log::log_line(&warning);
        let cfg = AppConfig::default();
        let mut saved_hash = None;
        if !path.exists() {
            match save_config(&cfg, &path) {
                Ok(hash) => saved_hash = Some(hash),
                Err(err) => crate::app_log::log_line(&format!(
                    "failed to write default config to {}: {err}",
                    path.display()
                )),
            }
        }
        return (cfg, path, Some(warning), saved_hash);
    }
    let cfg = AppConfig::default();
    let mut saved_hash = None;
    if !path.exists() {
        match save_config(&cfg, &path) {
            Ok(hash) => saved_hash = Some(hash),
            Err(err) => crate::app_log::log_line(&format!(
                "failed to create initial config at {}: {err}",
                path.display()
            )),
        }
    }
    (cfg, path, None, saved_hash)
}

/// Serialize and atomically replace the config file: write a temp file in
/// the same directory, sync it, then rename over the target, so a crash
/// mid-write never truncates the only copy. Returns the content hash (see
/// `hash_config_content`) of exactly what was written.
pub fn save_config(cfg: &AppConfig, path: &Path) -> Result<u64, String> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let content =
        toml::to_string_pretty(cfg).map_err(|e| format!("Failed to serialize config: {e}"))?;
    let hash = hash_config_content(&content);
    let tmp_path = path.with_extension("toml.tmp");
    let write_res = (|| -> Result<(), String> {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp config: {e}"))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("Failed to write temp config: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync temp config: {e}"))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace config file: {err}"));
    }
    Ok(hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_move_and_split_normalizes_cleanly() {
        let mut layout = DashboardLayout::default();
        assert_eq!(layout.columns().len(), 3);

        // Move Clock down to swap with Volume
        layout.move_widget(WidgetKind::Clock, MoveDirection::Down);
        let cols = layout.columns();
        assert_eq!(cols[0].2[0].kind, WidgetKind::Volume);
        assert_eq!(cols[0].2[1].kind, WidgetKind::Clock);

        // Move Clock left from col 0 splits it into a new leftmost column
        layout.move_widget(WidgetKind::Clock, MoveDirection::Left);
        let cols = layout.columns();
        assert_eq!(cols.len(), 4);
        assert_eq!(cols[0].2[0].kind, WidgetKind::Clock);
        assert_eq!(cols[1].2[0].kind, WidgetKind::Volume);

        // Move Volume right merges it into Telemetry/Visualizer column and compacts columns back to 3
        layout.move_widget(WidgetKind::Volume, MoveDirection::Right);
        let cols = layout.columns();
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[1].2.len(), 3);
    }

    #[test]
    fn layout_resize_preserves_totals_and_clamps_minimums() {
        let mut layout = DashboardLayout::default();
        let initial_sum: f32 = layout.column_weights.iter().sum();

        layout.resize_columns(0, 500.0);
        let after_sum: f32 = layout.column_weights.iter().sum();
        assert!((initial_sum - after_sum).abs() < 1e-3);
        assert!(layout.column_weights[1] >= initial_sum * 0.14 - 1e-3);

        layout.resize_rows(0, 0, -500.0);
        let col0 = &layout.columns()[0].2;
        assert!(col0[0].height_weight >= 16.0 - 1e-3);
        assert!((col0[0].height_weight + col0[1].height_weight - 100.0).abs() < 1e-3);
    }

    #[test]
    fn config_v0_migrates_1000ms_to_5000ms_and_defaults_to_dark_mode() {
        let old_toml = r#"
clock_format = "h12"
show_seconds = true
telemetry_interval_ms = 1000
"#;
        let mut cfg: AppConfig = toml::from_str(old_toml).expect("parse legacy config");
        assert_eq!(cfg.theme_mode, ThemeMode::Dark);
        assert!(cfg.migrate_and_normalize());
        assert_eq!(cfg.telemetry_interval_ms, 5000);
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);
    }

    #[test]
    fn layout_drop_and_equalize_work_cleanly() {
        let mut layout = DashboardLayout::default();
        layout.resize_columns(0, 20.0);
        layout.resize_rows(0, 0, 25.0);

        layout.equalize_all_columns();
        for w in &layout.column_weights {
            assert!((*w - (100.0 / 3.0)).abs() < 1e-3);
        }

        layout.equalize_column_rows(0);
        let col0 = &layout.columns()[0].2;
        assert!((col0[0].height_weight - 50.0).abs() < 1e-3);
        assert!((col0[1].height_weight - 50.0).abs() < 1e-3);

        // Drop standalone Launcher into a new leftmost column (reorders to col 0; still 3 columns)
        layout.drop_widget(WidgetKind::Launcher, DropTarget::NewColumn(0));
        let cols = layout.columns();
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].2[0].kind, WidgetKind::Launcher);

        // Split Clock out of col 1 ([Clock, Volume]) into a new leftmost column -> 4 columns
        layout.drop_widget(WidgetKind::Clock, DropTarget::NewColumn(0));
        let cols = layout.columns();
        assert_eq!(cols.len(), 4);
        assert_eq!(cols[0].2[0].kind, WidgetKind::Clock);

        // Drop Launcher under Clock in col 0 -> merges back to 3 columns
        layout.drop_widget(
            WidgetKind::Launcher,
            DropTarget::InsertInColumn { col: 0, order: 1 },
        );
        let cols = layout.columns();
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].2.len(), 2);
        assert_eq!(cols[0].2[1].kind, WidgetKind::Launcher);
    }

    #[test]
    fn config_v2_inserts_visualizer_directly_below_telemetry() {
        let legacy_v2 = r#"
config_version = 2

[layout]
column_weights = [35.0, 31.0, 34.0]

[[layout.widgets]]
kind = "clock"
column = 0
order = 0
height_weight = 41.0

[[layout.widgets]]
kind = "volume"
column = 0
order = 1
height_weight = 59.0

[[layout.widgets]]
kind = "telemetry"
column = 1
order = 0
height_weight = 100.0

[[layout.widgets]]
kind = "launcher"
column = 2
order = 0
height_weight = 100.0
"#;
        let mut cfg: AppConfig = toml::from_str(legacy_v2).expect("parse v2 config");
        assert!(cfg.migrate_and_normalize());
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);

        let cols = cfg.layout.columns();
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[1].2.len(), 2);
        assert_eq!(cols[1].2[0].kind, WidgetKind::Telemetry);
        assert_eq!(cols[1].2[1].kind, WidgetKind::Visualizer);
    }

    #[test]
    fn transparency_values_round_trip_and_clamp() {
        let cfg: AppConfig =
            toml::from_str("background_transparency = 0.4\ncard_transparency = 0.7\n")
                .expect("parse transparency config");
        assert!((cfg.background_transparency - 0.4).abs() < 1e-6);
        assert!((cfg.card_transparency - 0.7).abs() < 1e-6);

        let defaults = AppConfig::default();
        assert!((defaults.background_transparency - 0.65).abs() < 1e-6);
        assert!((defaults.card_transparency - 0.2).abs() < 1e-6);

        // Out-of-range hand edits are clamped and reported as changed so the
        // normalized values get persisted.
        let mut bad: AppConfig =
            toml::from_str("background_transparency = 5.0\ncard_transparency = -1.0\n")
                .expect("parse out-of-range config");
        assert!(bad.migrate_and_normalize());
        assert!((bad.background_transparency - 1.0).abs() < 1e-6);
        assert!((bad.card_transparency - 0.0).abs() < 1e-6);
    }

    #[test]
    fn theme_section_round_trips_and_defaults_omitted() {
        // A config with [theme] overrides parses and serializes losslessly.
        let with_theme = r##"
[theme.dark]
accent = "#A855F7"
background = "#12081F"

[theme.light]
accent_secondary = "#7C3AED"
card = "#FFFFFF"
"##;
        let cfg: AppConfig = toml::from_str(with_theme).expect("parse themed config");
        let dark = cfg
            .theme
            .overrides_for(ThemeMode::Dark)
            .expect("dark overrides");
        assert_eq!(dark.accent.as_deref(), Some("#A855F7"));
        assert_eq!(dark.background.as_deref(), Some("#12081F"));
        assert!(dark.accent_hover.is_none());
        let light = cfg
            .theme
            .overrides_for(ThemeMode::Light)
            .expect("light overrides");
        assert_eq!(light.accent_secondary.as_deref(), Some("#7C3AED"));
        assert_eq!(light.card.as_deref(), Some("#FFFFFF"));

        let text = toml::to_string(&cfg).expect("serialize");
        assert!(text.contains("[theme.dark]"));
        assert!(text.contains("[theme.light]"));

        // The default config has no [theme] table at all.
        let plain = toml::to_string(&AppConfig::default()).expect("serialize default");
        assert!(
            !plain.contains("[theme"),
            "default config must omit [theme]"
        );

        // Round-trip preserves the overrides.
        let reparsed: AppConfig = toml::from_str(&text).expect("reparse");
        assert_eq!(reparsed.theme, cfg.theme);
    }

    #[test]
    fn normalize_repairs_nan_transparency_and_bad_window_dims() {
        let mut cfg = AppConfig {
            background_transparency: f32::NAN,
            card_transparency: 2.0,
            window: WindowPlacement {
                width: f32::INFINITY,
                height: -50.0,
                ..Default::default()
            },
            settings_window: SettingsWindowPlacement {
                width: 1_000_000.0,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(cfg.migrate_and_normalize());
        assert_eq!(
            cfg.background_transparency,
            default_background_transparency()
        );
        assert_eq!(cfg.card_transparency, 1.0);
        assert_eq!(cfg.window.width, default_width());
        assert_eq!(cfg.window.height, default_height());
        assert_eq!(cfg.settings_window.width, MAX_WINDOW_DIMENSION);
    }

    #[test]
    fn normalize_dedupes_launcher_ids_and_clamps_interval() {
        let mk = |id: &str| LauncherItem {
            id: id.to_string(),
            label: "x".to_string(),
            kind: LauncherKind::App,
            target: "x".to_string(),
            args: None,
            badge: None,
            accent: None,
        };
        let mut cfg = AppConfig {
            telemetry_interval_ms: 10,
            launchers: vec![mk("dup"), mk("dup"), mk(""), mk("dup-2")],
            ..Default::default()
        };
        assert!(cfg.migrate_and_normalize());
        let ids: Vec<&str> = cfg.launchers.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["dup", "dup-2", "launcher-3", "dup-2-2"]);
        assert_eq!(cfg.telemetry_interval_ms, TELEMETRY_INTERVAL_MIN_MS);
    }

    #[test]
    fn future_config_version_skips_migration_but_sanitizes_in_memory() {
        let mut cfg = AppConfig {
            config_version: CURRENT_CONFIG_VERSION + 1,
            background_transparency: f32::NAN,
            window: WindowPlacement {
                width: f32::INFINITY,
                ..Default::default()
            },
            ..Default::default()
        };
        // No change reported (startup must not rewrite a future file) and
        // the version stays untouched, but non-finite values are repaired.
        assert!(!cfg.migrate_and_normalize());
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION + 1);
        assert_eq!(
            cfg.background_transparency,
            default_background_transparency()
        );
        assert_eq!(cfg.window.width, default_width());
    }

    #[test]
    fn save_config_is_atomic_and_returns_content_hash() {
        let dir = std::env::temp_dir().join(format!(
            "xeneon-cfg-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let path = dir.join("config.toml");
        let mut cfg = AppConfig::default();
        let hash1 = save_config(&cfg, &path).expect("first save");
        cfg.clock_format = ClockFormat::H12;
        let hash2 = save_config(&cfg, &path).expect("second save");
        assert_ne!(hash1, hash2);
        let reloaded = load_config_from_path(&path).expect("reload saved config");
        assert_eq!(reloaded.clock_format, ClockFormat::H12);
        assert_eq!(
            hash2,
            hash_config_content(&fs::read_to_string(&path).expect("read back"))
        );
        assert!(!path.with_extension("toml.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
