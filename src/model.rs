use crate::i18n::{AppLanguage, t, tf};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipKind {
    Text,
    Image,
    Files,
}

impl ClipKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Image => "image",
            ClipKind::Files => "files",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "image" => ClipKind::Image,
            "files" => ClipKind::Files,
            _ => ClipKind::Text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

impl FileEntry {
    pub fn from_path(path_str: &str) -> Self {
        let path = PathBuf::from(path_str);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| path_str.to_string());
        let meta = std::fs::metadata(&path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = meta
            .as_ref()
            .filter(|m| !m.is_dir())
            .map(|m| m.len())
            .unwrap_or(0);
        Self {
            path: path_str.to_string(),
            name,
            is_dir,
            size_bytes,
        }
    }

    pub fn exists(&self) -> bool {
        PathBuf::from(&self.path).exists()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: i64,
    pub content_hash: String,
    pub kind: ClipKind,
    pub text_content: Option<String>,
    pub html_content: Option<String>,
    pub rtf_content: Option<String>,
    pub image_path: Option<String>,
    pub thumb_path: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub files: Vec<FileEntry>,
    pub byte_size: u64,
    pub source_app: Option<String>,
    pub source_bundle_id: Option<String>,
    pub pinned: bool,
    pub collection_id: Option<i64>,
    pub first_copied_at: i64,
    pub last_copied_at: i64,
    pub copy_count: u64,
    pub sensitive_label: Option<String>,
    pub detected_color: Option<[u8; 4]>,
    pub is_url: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub manual_order: f64,
    /// Set on lightweight resident history snapshots when `text_content` was truncated in SQL.
    #[serde(skip)]
    pub text_truncated: bool,
    /// Indicates whether the stored SQLite row has HTML or RTF rich-text representations.
    #[serde(skip)]
    pub has_rich_text: bool,
}

impl ClipItem {
    pub fn searchable_text(&self) -> String {
        self.searchable_text_with(self.text_content.as_deref())
    }

    pub fn searchable_text_with(&self, text_override: Option<&str>) -> String {
        let mut base = match self.kind {
            ClipKind::Text => text_override.unwrap_or_default().to_string(),
            ClipKind::Files => {
                let mut out = String::new();
                for (i, f) in self.files.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    out.push_str(&f.name);
                    out.push(' ');
                    out.push_str(&f.path);
                }
                out
            }
            ClipKind::Image => {
                let dims = match (self.image_width, self.image_height) {
                    (Some(w), Some(h)) => format!("{}x{}", w, h),
                    _ => String::new(),
                };
                format!(
                    "image 图片 {} {}",
                    dims,
                    self.source_app.as_deref().unwrap_or("")
                )
            }
        };
        if let Some(note) = self
            .note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            base.push('\n');
            base.push_str(note);
        }
        base
    }

    pub fn is_sensitive(&self) -> bool {
        self.sensitive_label.is_some()
    }

    pub fn summary_line(&self, max_chars: usize) -> String {
        match self.kind {
            ClipKind::Text => {
                let raw = self.text_content.as_deref().unwrap_or("");
                truncate_chars(raw.trim(), max_chars)
            }
            ClipKind::Image => {
                let dims = match (self.image_width, self.image_height) {
                    (Some(w), Some(h)) => format!("{}×{}", w, h),
                    _ => "Image".to_string(),
                };
                let size = format_bytes(self.byte_size);
                tf("model.image_summary", &[("dims", &dims), ("size", &size)])
            }
            ClipKind::Files => {
                if self.files.is_empty() {
                    t("model.file_fallback").to_string()
                } else if self.files.len() == 1 {
                    truncate_chars(&self.files[0].name, max_chars)
                } else {
                    let name = truncate_chars(&self.files[0].name, max_chars.saturating_sub(12));
                    let count = self.files.len().to_string();
                    tf("model.files_multi", &[("name", &name), ("count", &count)])
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub color_hex: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryFilter {
    All,
    Text,
    Image,
    Files,
    Pinned,
    Collection(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchMode {
    Exact,
    Fuzzy,
    Regex,
}

impl SearchMode {
    pub fn label(&self) -> &'static str {
        match self {
            SearchMode::Exact => t("model.search_mode.exact"),
            SearchMode::Fuzzy => t("model.search_mode.fuzzy"),
            SearchMode::Regex => t("model.search_mode.regex"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CopyTriggerMode {
    #[default]
    DoubleClick,
    SingleClick,
}

impl CopyTriggerMode {
    pub fn label(&self) -> &'static str {
        match self {
            CopyTriggerMode::DoubleClick => t("model.copy_trigger.double_click"),
            CopyTriggerMode::SingleClick => t("model.copy_trigger.single_click"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortOrder {
    LastCopiedAt,
    FirstCopiedAt,
    CopyCount,
    Manual,
}

impl SortOrder {
    pub fn label(&self) -> &'static str {
        match self {
            SortOrder::LastCopiedAt => t("model.sort_order.last_copied"),
            SortOrder::FirstCopiedAt => t("model.sort_order.first_copied"),
            SortOrder::CopyCount => t("model.sort_order.copy_count"),
            SortOrder::Manual => t("model.sort_order.manual"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RowDragBehavior {
    #[default]
    MoveWindow,
    DragItem,
}

impl RowDragBehavior {
    pub fn label(&self) -> &'static str {
        match self {
            RowDragBehavior::MoveWindow => t("model.row_drag.move_window"),
            RowDragBehavior::DragItem => t("model.row_drag.drag_item"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PopupPosition {
    Cursor,
    ScreenCenter,
    WindowCenter,
    Tray,
}

impl PopupPosition {
    pub fn label(&self) -> &'static str {
        match self {
            PopupPosition::Cursor => t("model.popup_pos.cursor"),
            PopupPosition::ScreenCenter => t("model.popup_pos.screen_center"),
            PopupPosition::WindowCenter => t("model.popup_pos.window_center"),
            PopupPosition::Tray => t("model.popup_pos.tray"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinPosition {
    Top,
    Bottom,
}

impl PinPosition {
    pub fn label(&self) -> &'static str {
        match self {
            PinPosition::Top => t("model.pin_pos.top"),
            PinPosition::Bottom => t("model.pin_pos.bottom"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchHighlight {
    Bold,
    Italic,
    Underline,
}

impl MatchHighlight {
    pub fn label(&self) -> &'static str {
        match self {
            MatchHighlight::Bold => t("model.highlight.bold"),
            MatchHighlight::Italic => t("model.highlight.italic"),
            MatchHighlight::Underline => t("model.highlight.underline"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchBoxVisibility {
    Always,
    WhileTyping,
}

impl SearchBoxVisibility {
    pub fn label(&self) -> &'static str {
        match self {
            SearchBoxVisibility::Always => t("model.search_vis.always"),
            SearchBoxVisibility::WhileTyping => t("model.search_vis.while_typing"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(&self) -> &'static str {
        match self {
            ThemeMode::System => t("model.theme.system"),
            ThemeMode::Dark => t("model.theme.dark"),
            ThemeMode::Light => t("model.theme.light"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiDensity {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

impl UiDensity {
    pub fn label(&self) -> &'static str {
        match self {
            UiDensity::Compact => t("model.density.compact"),
            UiDensity::Standard => t("model.density.standard"),
            UiDensity::Comfortable => t("model.density.comfortable"),
        }
    }

    pub fn base_row_height(&self) -> f32 {
        match self {
            UiDensity::Compact => 28.0,
            UiDensity::Standard => 34.0,
            UiDensity::Comfortable => 42.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppearancePreset {
    Default,
    Compact,
    HighContrast,
    LargeText,
}

impl AppearancePreset {
    pub fn label(&self) -> &'static str {
        match self {
            AppearancePreset::Default => t("model.preset.default"),
            AppearancePreset::Compact => t("model.preset.compact"),
            AppearancePreset::HighContrast => t("model.preset.high_contrast"),
            AppearancePreset::LargeText => t("model.preset.large_text"),
        }
    }
}

pub const THEME_BUNDLE_SCHEMA: &str = "earth-theme-v1";
pub const MAX_THEME_JSON_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    /// Custom accent hex color (`#RRGGBB`); empty uses system blue.
    pub accent_color: String,
    /// Optional UI font option ID (empty = follow system).
    pub ui_font: String,
    /// Optional monospace font option ID (empty = follow system).
    pub mono_font: String,
    pub density: UiDensity,
    /// Card and row corner radius in logical pixels (`0..=20`, default `12`).
    pub corner_radius: u8,
    pub list_font_size: f32,
    pub preview_font_size: f32,
    pub high_contrast: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            accent_color: String::new(),
            ui_font: String::new(),
            mono_font: String::new(),
            density: UiDensity::Standard,
            corner_radius: 12,
            list_font_size: 13.0,
            preview_font_size: 12.5,
            high_contrast: false,
        }
    }
}

impl AppearanceSettings {
    pub fn clamped_list_font_size(&self) -> f32 {
        if self.list_font_size.is_finite() {
            self.list_font_size.clamp(11.0, 18.0)
        } else {
            13.0
        }
    }

    pub fn clamped_preview_font_size(&self) -> f32 {
        if self.preview_font_size.is_finite() {
            self.preview_font_size.clamp(11.0, 20.0)
        } else {
            12.5
        }
    }

    pub fn clamped_corner_radius(&self) -> u8 {
        self.corner_radius.min(20)
    }

    pub fn effective_row_height(&self) -> f32 {
        let base = self.density.base_row_height();
        let min_for_font = (self.clamped_list_font_size() + 18.0).round();
        base.max(min_for_font)
    }

    pub fn sanitized(&self) -> Self {
        let sanitize_font = |raw: &str| -> String {
            let trimmed = raw.trim();
            if trimmed.len() > 128 || trimmed.chars().any(char::is_control) {
                String::new()
            } else {
                trimmed.to_string()
            }
        };
        let accent = self.accent_color.trim();
        let accent_color =
            if accent.is_empty() || crate::transforms::detect_hex_color(accent).is_some() {
                accent.to_string()
            } else {
                String::new()
            };
        Self {
            accent_color,
            ui_font: sanitize_font(&self.ui_font),
            mono_font: sanitize_font(&self.mono_font),
            density: self.density,
            corner_radius: self.clamped_corner_radius(),
            list_font_size: self.clamped_list_font_size(),
            preview_font_size: self.clamped_preview_font_size(),
            high_contrast: self.high_contrast,
        }
    }

    pub fn apply_preset(&mut self, preset: AppearancePreset) {
        match preset {
            AppearancePreset::Default => {
                *self = Self::default();
            }
            AppearancePreset::Compact => {
                self.density = UiDensity::Compact;
                self.corner_radius = 8;
                self.list_font_size = 11.5;
                self.preview_font_size = 11.5;
                self.high_contrast = false;
            }
            AppearancePreset::HighContrast => {
                self.accent_color = "#0050B3".to_string();
                self.density = UiDensity::Standard;
                self.corner_radius = 8;
                self.list_font_size = 13.5;
                self.preview_font_size = 13.0;
                self.high_contrast = true;
            }
            AppearancePreset::LargeText => {
                self.density = UiDensity::Comfortable;
                self.corner_radius = 14;
                self.list_font_size = 15.5;
                self.preview_font_size = 15.0;
                self.high_contrast = false;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeBundle {
    pub schema: String,
    pub theme_mode: ThemeMode,
    pub appearance: AppearanceSettings,
}

impl ThemeBundle {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            schema: THEME_BUNDLE_SCHEMA.to_string(),
            theme_mode: settings.theme_mode,
            appearance: settings.appearance.sanitized(),
        }
    }

    pub fn to_pretty_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("序列化主题配置失败: {e}"))
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        if raw.len() > MAX_THEME_JSON_BYTES {
            return Err("主题文件过大（上限 64 KiB）".into());
        }
        let parsed: Self =
            serde_json::from_str(raw).map_err(|e| format!("主题 JSON 格式无效: {e}"))?;
        if parsed.schema != THEME_BUNDLE_SCHEMA {
            return Err(format!("不支持的主题格式版本: {}", parsed.schema));
        }
        let accent = parsed.appearance.accent_color.trim();
        if !accent.is_empty() && crate::transforms::detect_hex_color(accent).is_none() {
            return Err("主题中的强调色不是有效的十六进制颜色".into());
        }
        Ok(Self {
            schema: THEME_BUNDLE_SCHEMA.to_string(),
            theme_mode: parsed.theme_mode,
            appearance: parsed.appearance.sanitized(),
        })
    }

    pub fn apply_to(&self, settings: &mut AppSettings) {
        settings.theme_mode = self.theme_mode;
        settings.appearance = self.appearance.sanitized();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteBehavior {
    /// Follow settings (auto paste if enabled, plain text if enabled).
    Default,
    /// Only copy to clipboard, do not paste.
    CopyOnly,
    /// Copy and paste immediately with original formatting.
    CopyAndPaste,
    /// Copy and paste immediately as plain text.
    CopyAndPastePlainText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // General
    pub language: AppLanguage,
    pub launch_at_login: bool,
    pub check_updates: bool,
    pub hotkey_open: String,
    pub hotkey_pin: String,
    pub hotkey_delete: String,
    pub hotkey_preview: String,
    pub search_mode: SearchMode,
    pub copy_trigger_mode: CopyTriggerMode,
    pub row_drag_behavior: RowDragBehavior,
    pub auto_paste: bool,
    pub plain_text_paste: bool,

    // Storage
    pub save_files: bool,
    pub save_images: bool,
    pub save_text: bool,
    pub max_history: usize,
    pub max_text_mib: usize,
    pub max_image_mib: usize,
    pub max_image_megapixels: u64,
    pub sort_order: SortOrder,

    // Appearance
    pub theme_mode: ThemeMode,
    pub appearance: AppearanceSettings,
    pub popup_position: PopupPosition,
    pub pin_position: PinPosition,
    pub match_highlight: MatchHighlight,
    pub show_special_symbols: bool,
    pub show_tray_icon: bool,
    pub show_clipboard_in_menubar: bool,
    pub tray_recent_count: usize,
    pub search_box_visibility: SearchBoxVisibility,
    pub show_source_app_badge: bool,
    pub show_hex_color_swatch: bool,
    pub show_footer_menu: bool,

    // Ignore & Privacy
    pub ignored_apps: Vec<String>,
    pub ignore_only_outside_list: bool,
    pub ignored_clipboard_types: Vec<String>,
    pub ignored_regexes: Vec<String>,
    pub enable_privacy_masking: bool,

    // Advanced
    pub paused: bool,
    pub ignore_next_event: bool,
    pub clear_on_exit: bool,
    pub clear_system_clipboard_too: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let (hotkey_open, hotkey_delete) =
            ("Shift+Super+C".to_string(), "Alt+Backspace".to_string());
        #[cfg(not(target_os = "macos"))]
        let (hotkey_open, hotkey_delete) = ("Shift+Alt+V".to_string(), "Alt+Delete".to_string());
        #[cfg(target_os = "macos")]
        let hotkey_preview = "Shift+Super+P".to_string();
        #[cfg(not(target_os = "macos"))]
        let hotkey_preview = "Ctrl+Shift+P".to_string();

        Self {
            language: AppLanguage::System,
            launch_at_login: false,
            check_updates: true,
            hotkey_open,
            hotkey_pin: "Alt+P".to_string(),
            hotkey_delete,
            hotkey_preview,
            search_mode: SearchMode::Fuzzy,
            copy_trigger_mode: CopyTriggerMode::DoubleClick,
            row_drag_behavior: RowDragBehavior::MoveWindow,
            auto_paste: true,
            plain_text_paste: false,

            save_files: true,
            save_images: true,
            save_text: true,
            max_history: 200,
            max_text_mib: 2,
            max_image_mib: 20,
            max_image_megapixels: 40,
            sort_order: SortOrder::LastCopiedAt,

            theme_mode: ThemeMode::System,
            appearance: AppearanceSettings::default(),
            popup_position: PopupPosition::Cursor,
            pin_position: PinPosition::Bottom,
            match_highlight: MatchHighlight::Bold,
            show_special_symbols: true,
            show_tray_icon: true,
            show_clipboard_in_menubar: false,
            tray_recent_count: 6,
            search_box_visibility: SearchBoxVisibility::Always,
            show_source_app_badge: true,
            show_hex_color_swatch: true,
            show_footer_menu: true,

            ignored_apps: vec![
                "com.agilebits.onepassword7".to_string(),
                "com.1password.1password".to_string(),
                "com.bitwarden.desktop".to_string(),
                "com.apple.keychainaccess".to_string(),
                "1Password.exe".to_string(),
                "Bitwarden.exe".to_string(),
                "KeePassXC.exe".to_string(),
            ],
            ignore_only_outside_list: false,
            ignored_clipboard_types: vec![
                "org.nspasteboard.ConcealedType".to_string(),
                "org.nspasteboard.TransientType".to_string(),
                "org.nspasteboard.AutoGeneratedType".to_string(),
                "ExcludeClipboardContentFromMonitorProcessing".to_string(),
                "CanIncludeInClipboardHistory".to_string(),
            ],
            ignored_regexes: Vec::new(),
            enable_privacy_masking: true,

            paused: false,
            ignore_next_event: false,
            clear_on_exit: false,
            clear_system_clipboard_too: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActiveAppInfo {
    pub app_name: String,
    pub process_or_bundle: String,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub pid: u64,
    pub window_rect: Option<(f32, f32, f32, f32)>,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub window_handle: Option<isize>,
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (count, ch) in text.chars().enumerate() {
        if count >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn obsolete_settings_are_ignored_without_losing_supported_values() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"auto_open_preview":true,"preview_delay_ms":50,"image_height":80,"show_app_name_in_search":false,"max_history":321}"#,
        ).unwrap();
        assert_eq!(settings.max_history, 321);
        let serialized = serde_json::to_value(settings).unwrap();
        for field in [
            "auto_open_preview",
            "preview_delay_ms",
            "image_height",
            "show_app_name_in_search",
        ] {
            assert!(
                serialized.get(field).is_none(),
                "obsolete field retained: {field}"
            );
        }
    }

    #[test]
    fn theme_bundle_roundtrips_clamps_bounds_and_rejects_invalid_inputs() {
        let settings = AppSettings {
            theme_mode: ThemeMode::Dark,
            appearance: AppearanceSettings {
                accent_color: "#AF52DE".into(),
                ui_font: "PingFangSC".into(),
                mono_font: "Menlo".into(),
                density: UiDensity::Compact,
                corner_radius: 0,
                list_font_size: 14.0,
                preview_font_size: 15.0,
                high_contrast: true,
            },
            ..AppSettings::default()
        };
        let json = ThemeBundle::from_settings(&settings)
            .to_pretty_json()
            .unwrap();
        let parsed = ThemeBundle::from_json_str(&json).unwrap();
        assert_eq!(parsed.theme_mode, ThemeMode::Dark);
        assert_eq!(parsed.appearance.corner_radius, 0);
        assert_eq!(parsed.appearance.ui_font, "PingFangSC");
        assert_eq!(parsed.appearance.mono_font, "Menlo");

        let mut target = AppSettings::default();
        parsed.apply_to(&mut target);
        assert_eq!(target.appearance, settings.appearance);

        // Out-of-range numeric values are clamped safely
        let extreme = r#"{"schema":"earth-theme-v1","theme_mode":"Light","appearance":{"corner_radius":99,"list_font_size":40.0,"preview_font_size":4.0}}"#;
        let clamped = ThemeBundle::from_json_str(extreme).unwrap();
        assert_eq!(clamped.appearance.corner_radius, 20);
        assert_eq!(clamped.appearance.list_font_size, 18.0);
        assert_eq!(clamped.appearance.preview_font_size, 11.0);

        // Rejects wrong schema, bad hex, and oversized payloads
        assert!(
            ThemeBundle::from_json_str(
                r#"{"schema":"earth-theme-v99","theme_mode":"Light","appearance":{}}"#
            )
            .is_err()
        );
        assert!(
            ThemeBundle::from_json_str(
                r#"{"schema":"earth-theme-v1","theme_mode":"Light","appearance":{"accent_color":"not-a-color"}}"#
            )
            .is_err()
        );
        let huge = " ".repeat(MAX_THEME_JSON_BYTES + 1);
        assert!(ThemeBundle::from_json_str(&huge).is_err());
    }
}
