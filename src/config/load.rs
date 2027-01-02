//! Finding, reading and parsing the config file: where it is, when it changed, and each
//! `key = value` line applied over the defaults in `schema`.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

use egui::Color32;

use super::schema::{Config, ConfigEnum, TabBar};
use super::{FONT_MAX, FONT_MIN};

/// `value` as `T`, or an error naming `key` and the words it takes:
/// "invalid ssh-mic `loud` (off, manual or auto)".
fn word<T: ConfigEnum>(key: &str, value: &str) -> Result<T, String> {
    T::from_word(value).ok_or_else(|| {
        let list = match T::VALUES {
            [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            values => values.concat(),
        };
        format!("invalid {key} `{value}` ({list})")
    })
}

/// A config file given with `--config`, used instead of the default location.
static PATH_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Read the config from `path` from now on (for `--config`). Call before the first `load`.
pub fn set_path(path: PathBuf) {
    let _ = PATH_OVERRIDE.set(path);
}

pub fn config_path() -> PathBuf {
    if let Some(p) = PATH_OVERRIDE.get() {
        return p.clone();
    }
    crate::platform::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("config")
}

/// When the config file was last changed (`None` if it doesn't exist).
pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}

impl Config {
    /// The config file read over the defaults. Lines it can't read are skipped, printed, and
    /// kept in [`Config::warnings`].
    pub fn load() -> Self {
        let path = config_path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let cfg = Self::parse(&text, &path.display().to_string());
        for w in &cfg.warnings {
            eprintln!("nex: {w}");
        }
        cfg
    }

    /// Config `text` over the defaults; `path` names the file in [`Config::warnings`].
    pub fn parse(text: &str, path: &str) -> Self {
        let mut cfg = Config::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                cfg.warnings.push(format!("{path}:{}: expected `key = value`", n + 1));
                continue;
            };
            if let Err(e) = cfg.apply(key.trim(), unquote(strip_comment(value).trim())) {
                cfg.warnings.push(format!("{path}:{}: {e}", n + 1));
            }
        }
        cfg
    }

    pub(super) fn apply(&mut self, key: &str, value: &str) -> Result<(), String> {
        let color = |v: &str| parse_color(v).ok_or_else(|| format!("invalid color `{v}`"));
        let float = |v: &str| v.parse::<f32>().map_err(|_| format!("invalid number `{v}`"));
        let boolean = |v: &str| match v {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("invalid boolean `{v}`")),
        };
        match key {
            "font-family" => self.font_family = value.to_string(),
            "font-size" => self.font_size = float(value)?.clamp(FONT_MIN, FONT_MAX),
            "adjust-cell-height" => {
                // Accept "10%" or a fraction like "0.1".
                let v = value.trim_end_matches('%');
                let f = float(v)?;
                self.cell_height_adjust = if value.ends_with('%') { f / 100.0 } else { f };
            }
            "background" => self.background = color(value)?,
            "foreground" => self.foreground = color(value)?,
            "cursor-color" => self.cursor_color = color(value)?,
            "selection-background" => self.selection_background = color(value)?,
            "selection-foreground" => self.selection_foreground = Some(color(value)?),
            "accent" => self.accent = color(value)?,
            "tab-attention-color" => self.tab_attention_color = Some(color(value)?),
            "palette" => {
                // Ghostty syntax: `palette = 4=#6cb6ff`
                let (idx, col) = value.split_once('=').ok_or("expected `palette = N=#rrggbb`")?;
                let idx: usize = idx.trim().parse().map_err(|_| "invalid palette index")?;
                if idx >= 16 {
                    return Err("only palette entries 0-15 are configurable".into());
                }
                self.palette[idx] = color(col.trim())?;
            }
            "background-opacity" => self.background_opacity = float(value)?.clamp(0.0, 1.0),
            "background-style" => self.background_style = word(key, value)?,
            "glass" => self.glass = boolean(value)?,
            "unfocused-split-opacity" => self.unfocused_split_opacity = float(value)?.clamp(0.15, 1.0),
            "window-padding" | "window-padding-x" => self.window_padding = float(value)?.max(0.0),
            "window-decorations" => self.window_decorations = boolean(value)?,
            "window-controls" => self.window_controls = boolean(value)?,
            "pane-headers" => self.pane_headers = boolean(value)?,
            "animations" => self.animations = boolean(value)?,
            "tab-animation" => self.tab_animation = word(key, value)?,
            "explorer-view" => self.explorer_view = word(key, value)?,
            "tab-bar" => self.tab_bar = word(key, value)?,
            "agents-tab" => self.agents_tab = word(key, value)?,
            "agents-same-tab-key" => self.agents_same_tab_key = word(key, value)?,
            // The old name of `tab-bar`, still read so existing configs keep working.
            "mobile" => self.tab_bar = if boolean(value)? { TabBar::Sidebar } else { TabBar::Top },
            "cursor-style" => self.cursor_style = word(key, value)?,
            "cursor-style-blink" => self.cursor_blink = boolean(value)?,
            // Ghostty's `clipboard` (copy to the clipboard too) is what nex's copy-on-select does.
            "copy-on-select" => {
                self.copy_on_select = match value {
                    "clipboard" => true,
                    _ => boolean(value).map_err(|_| format!("invalid copy-on-select `{value}` (true, false or clipboard)"))?,
                }
            }
            "clipboard-toasts" => self.clipboard_toasts = boolean(value)?,
            "selection-menu" => self.selection_menu = boolean(value)?,
            "ssh-upload" => self.ssh_upload = boolean(value)?,
            "ssh-follow" => self.ssh_follow = boolean(value)?,
            "ssh-agents" => self.ssh_agents = boolean(value)?,
            "ssh-agent-shim" => self.ssh_agent_shim = word(key, value)?,
            "ssh-mic" => self.ssh_mic = word(key, value)?,
            "scrollback-limit" => self.scrollback_limit = value.parse().map_err(|_| "invalid scrollback-limit")?,
            "restore-session" => self.restore_session = boolean(value)?,
            "system-notifications" => self.system_notifications = boolean(value)?,
            "device-key-days" => {
                self.device_key_days =
                    value.parse().ok().filter(|&d| (1..=3650).contains(&d)).ok_or_else(|| format!("invalid device-key-days `{value}` (1 to 3650)"))?
            }
            "command" => self.command = Some(value.to_string()).filter(|s| !s.is_empty()),
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

/// Remove a trailing `# comment`. A `#` only starts a comment after whitespace, so color
/// values like `#1f1b1e` are kept.
pub(super) fn strip_comment(value: &str) -> &str {
    let v = value.trim_start();
    let bytes = v.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'#' && bytes[i - 1].is_ascii_whitespace() {
            return &v[..i];
        }
    }
    v
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

pub fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some(Color32::from_rgb(p(0)?, p(2)?, p(4)?))
}

pub(super) fn hex(s: &str) -> Color32 {
    parse_color(s).expect("valid builtin color")
}
