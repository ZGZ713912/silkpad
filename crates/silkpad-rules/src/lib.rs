//! Gesture → action rule engine and TOML configuration persistence.

use std::fs;
use std::path::{Path, PathBuf};

use silkpad_core::config::{Action, Config, GestureRule, GestureTrigger, SwipeDirection};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("toml parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("toml serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
}

/// Default config path: `$XDG_CONFIG_HOME/silkpad/config.toml` or `~/.config/silkpad/config.toml`.
pub fn default_config_path() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("silkpad/config.toml");
        }
    }
    let home = std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(home).join(".config/silkpad/config.toml")
}

/// Load config from `path`, returning sanitized macOS defaults if the file does not exist yet.
pub fn load_or_default(path: &Path) -> Result<Config, Error> {
    if !path.exists() {
        return Ok(Config::macos_defaults());
    }
    let raw = fs::read_to_string(path)?;
    let mut cfg: Config = toml::from_str(&raw)?;
    cfg.sanitize();
    Ok(cfg)
}

/// Atomically persist `cfg` to `path` (creates parent directories if needed).
pub fn save_atomic(path: &Path, cfg: &Config) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut sanitized = cfg.clone();
    sanitized.sanitize();
    let content = toml::to_string_pretty(&sanitized)?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Case-insensitive `|`-separated app class matcher (e.g. `"firefox|zen|chromium"`).
pub fn app_matches(pattern: &str, active_app: Option<&str>) -> bool {
    let Some(app) = active_app else {
        return false;
    };
    let app_lc = app.to_ascii_lowercase();
    pattern
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|pat| {
            let p = pat.to_ascii_lowercase();
            app_lc == p || app_lc.contains(&p)
        })
}

fn trigger_specificity(rule_trigger: &GestureTrigger, actual: &GestureTrigger) -> Option<u8> {
    match (rule_trigger, actual) {
        (
            GestureTrigger::Swipe {
                fingers: rf,
                direction: rd,
            },
            GestureTrigger::Swipe {
                fingers: af,
                direction: ad,
            },
        ) if rf == af && rd.matches(*ad) => {
            // Exact direction beats Horizontal/Vertical wildcard.
            Some(if rd == ad { 2 } else { 1 })
        }
        (a, b) if a == b => Some(2),
        _ => None,
    }
}

/// Find the highest-priority enabled rule matching `trigger` for `active_app`.
///
/// Priority order:
/// 1. App-specific rule with exact direction match
/// 2. App-specific rule with axis wildcard match
/// 3. Global rule with exact direction match
/// 4. Global rule with axis wildcard match
pub fn match_rule<'a>(
    cfg: &'a Config,
    trigger: &GestureTrigger,
    active_app: Option<&str>,
) -> Option<&'a GestureRule> {
    let mut best: Option<(u8, &'a GestureRule)> = None;
    for rule in &cfg.rules {
        if !rule.enabled || matches!(rule.action, Action::Disabled) {
            continue;
        }
        let Some(dir_spec) = trigger_specificity(&rule.gesture, trigger) else {
            continue;
        };
        let app_bonus = match rule.app.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(pat) => {
                if !app_matches(pat, active_app) {
                    continue;
                }
                10
            }
            None => 0,
        };
        let score = app_bonus + dir_spec;
        if best.map_or(true, |(best_score, _)| score > best_score) {
            best = Some((score, rule));
        }
    }
    best.map(|(_, r)| r)
}

/// Returns true if an active swipe with `(fingers, direction)` should drive
/// Hyprland's continuous 1:1 workspace swipe.
pub fn is_workspace_swipe_1to1(
    cfg: &Config,
    fingers: u8,
    direction: Option<SwipeDirection>,
    active_app: Option<&str>,
) -> bool {
    let probe_dir = direction.unwrap_or(SwipeDirection::Horizontal);
    if !probe_dir.is_horizontal() {
        return false;
    }
    let trigger = GestureTrigger::Swipe {
        fingers,
        direction: probe_dir,
    };
    matches!(
        match_rule(cfg, &trigger, active_app).map(|r| &r.action),
        Some(Action::WorkspaceSwipe1To1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use silkpad_core::config::PinchDirection;

    #[test]
    fn toml_roundtrip_defaults() {
        let cfg = Config::macos_defaults();
        let s = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn app_specific_rule_overrides_global() {
        let mut cfg = Config::macos_defaults();
        cfg.rules.push(GestureRule {
            id: "browser_4f_up".into(),
            enabled: true,
            name: "New Tab in Browser".into(),
            gesture: GestureTrigger::Swipe {
                fingers: 4,
                direction: SwipeDirection::Up,
            },
            app: Some("firefox|zen|chromium".into()),
            action: Action::KeyCombo {
                keys: vec!["LEFTCTRL".into(), "T".into()],
            },
        });

        let trigger = GestureTrigger::Swipe {
            fingers: 4,
            direction: SwipeDirection::Up,
        };
        let zen = match_rule(&cfg, &trigger, Some("zen-browser")).unwrap();
        assert_eq!(zen.id, "browser_4f_up");

        let term = match_rule(&cfg, &trigger, Some("kitty")).unwrap();
        assert_eq!(term.id, "4f_swipe_up_overview");
    }

    #[test]
    fn workspace_swipe_detection_matches_horizontal_4f() {
        let cfg = Config::macos_defaults();
        assert!(is_workspace_swipe_1to1(
            &cfg,
            4,
            Some(SwipeDirection::Left),
            None
        ));
        assert!(is_workspace_swipe_1to1(
            &cfg,
            4,
            Some(SwipeDirection::Right),
            None
        ));
        assert!(!is_workspace_swipe_1to1(
            &cfg,
            4,
            Some(SwipeDirection::Up),
            None
        ));
    }

    #[test]
    fn pinch_rule_matches() {
        let cfg = Config::macos_defaults();
        let r = match_rule(
            &cfg,
            &GestureTrigger::Pinch {
                fingers: 4,
                direction: PinchDirection::In,
            },
            None,
        )
        .unwrap();
        assert_eq!(r.id, "4f_pinch_in_launcher");
    }
}
