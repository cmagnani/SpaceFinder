use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

const EN_JSON: &str = include_str!("../locales/en.json");
const FR_JSON: &str = include_str!("../locales/fr.json");
const DE_JSON: &str = include_str!("../locales/de.json");
const ES_JSON: &str = include_str!("../locales/es.json");

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Auto,
    En,
    Fr,
    De,
    Es,
}

impl Language {
    pub fn all() -> [Language; 5] {
        [
            Language::Auto,
            Language::Fr,
            Language::En,
            Language::De,
            Language::Es,
        ]
    }

    pub fn native_name(self, tr: &Translations) -> String {
        match self {
            Language::Auto => tr.lang_auto.clone(),
            Language::En => "English".to_string(),
            Language::Fr => "Français".to_string(),
            Language::De => "Deutsch".to_string(),
            Language::Es => "Español".to_string(),
        }
    }

    /// Resolve `Language::Auto` against Linux locale environment variables (`LC_ALL`, `LC_MESSAGES`, `LANG`).
    pub fn resolve(self) -> Language {
        if self != Language::Auto {
            return self;
        }
        detect_system_language()
    }
}

pub fn detect_system_language() -> Language {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if let Some(lang) = parse_locale_code(&val) {
                return lang;
            }
        }
    }
    Language::En
}

pub fn parse_locale_code(raw: &str) -> Option<Language> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "C" || trimmed == "POSIX" {
        return None;
    }
    let code = trimmed
        .split(['_', '-', '.', '@'])
        .next()?
        .to_ascii_lowercase();
    match code.as_str() {
        "fr" => Some(Language::Fr),
        "en" => Some(Language::En),
        "de" => Some(Language::De),
        "es" => Some(Language::Es),
        _ => None,
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Translations {
    pub app_subtitle: String,
    pub welcome_tagline: String,
    pub btn_open: String,
    pub btn_open_folder: String,
    pub btn_open_tooltip: String,
    pub btn_volumes: String,
    pub btn_volumes_tooltip: String,
    pub btn_back: String,
    pub btn_back_tooltip: String,
    pub btn_rescan_tooltip: String,
    pub btn_options: String,
    pub btn_list: String,
    pub btn_list_tooltip: String,
    pub btn_search: String,
    pub btn_search_tooltip: String,
    pub btn_scan: String,
    pub btn_scan_home: String,
    pub btn_cancel: String,
    pub color_depth: String,
    pub color_type: String,
    pub color_age: String,
    pub opt_display: String,
    pub opt_show_free_space: String,
    pub opt_one_fs: String,
    pub opt_size_calc: String,
    pub opt_size_allocated: String,
    pub opt_size_apparent: String,
    pub opt_theme: String,
    pub opt_theme_dark: String,
    pub opt_theme_light: String,
    pub opt_language: String,
    pub lang_auto: String,
    pub mounted_volumes: String,
    pub volume_free_pct: String,
    pub filter_label: String,
    pub filter_hint: String,
    pub filter_results: String,
    pub scan_progress: String,
    pub scan_starting: String,
    pub scan_done_toast: String,
    pub scan_subtree_done_toast: String,
    pub scan_cancelled_toast: String,
    pub scan_error_toast: String,
    pub sidebar_results: String,
    pub sidebar_largest: String,
    pub summary_stats: String,
    pub free_space: String,
    pub status_free_space: String,
    pub status_item_info: String,
    pub status_ready: String,
    pub hud_dir_meta: String,
    pub ctx_none: String,
    pub ctx_zoom_in: String,
    pub ctx_open: String,
    pub ctx_reveal: String,
    pub ctx_terminal: String,
    pub ctx_copy_path: String,
    pub ctx_rescan: String,
    pub ctx_trash: String,
    pub ctx_delete_permanent: String,
    pub toast_path_copied: String,
    pub toast_trashed: String,
    pub toast_deleted: String,
    pub toast_error: String,
    pub modal_delete_title: String,
    pub modal_trash_title: String,
    pub modal_delete_warning: String,
    pub modal_trash_prompt: String,
    pub modal_size: String,
    pub modal_confirm_delete: String,
    pub modal_confirm_trash: String,
    pub dialog_pick_folder: String,
    pub legend_video: String,
    pub legend_audio: String,
    pub legend_images: String,
    pub legend_archives: String,
    pub legend_code: String,
    pub legend_docs: String,
    pub legend_binaries: String,
    pub legend_other: String,
    pub legend_age_24h: String,
    pub legend_age_7d: String,
    pub legend_age_30d: String,
    pub legend_age_6m: String,
    pub legend_age_1y: String,
    pub legend_age_old: String,
    pub age_unknown: String,
    pub age_just_now: String,
    pub age_minutes: String,
    pub age_hours: String,
    pub age_days: String,
    pub age_months: String,
    pub age_years: String,
}

impl Translations {
    pub fn load(lang: Language) -> Self {
        let resolved = lang.resolve();
        let json = match resolved {
            Language::Fr => FR_JSON,
            Language::De => DE_JSON,
            Language::Es => ES_JSON,
            Language::En | Language::Auto => EN_JSON,
        };
        serde_json::from_str(json)
            .unwrap_or_else(|_| serde_json::from_str(EN_JSON).expect("valid embedded en.json"))
    }

    pub fn format_age(&self, mtime_secs: i64) -> String {
        if mtime_secs <= 0 {
            return self.age_unknown.clone();
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let diff = (now - mtime_secs).max(0);
        if diff < 60 {
            self.age_just_now.clone()
        } else if diff < 3600 {
            fmt1(&self.age_minutes, &(diff / 60).to_string())
        } else if diff < 86_400 {
            fmt1(&self.age_hours, &(diff / 3600).to_string())
        } else if diff < 86_400 * 30 {
            fmt1(&self.age_days, &(diff / 86_400).to_string())
        } else if diff < 86_400 * 365 {
            fmt1(&self.age_months, &(diff / (86_400 * 30)).to_string())
        } else {
            let years = format!("{:.1}", diff as f64 / (86_400.0 * 365.25));
            fmt1(&self.age_years, &years)
        }
    }
}

pub fn fmt1(template: &str, a: &str) -> String {
    template.replace("{0}", a)
}

pub fn fmt2(template: &str, a: &str, b: &str) -> String {
    template.replace("{0}", a).replace("{1}", b)
}

pub fn fmt3(template: &str, a: &str, b: &str, c: &str) -> String {
    template
        .replace("{0}", a)
        .replace("{1}", b)
        .replace("{2}", c)
}

pub fn fmt5(template: &str, a: &str, b: &str, c: &str, d: &str, e: &str) -> String {
    template
        .replace("{0}", a)
        .replace("{1}", b)
        .replace("{2}", c)
        .replace("{3}", d)
        .replace("{4}", e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_locale_jsons_parse() {
        for (name, raw) in [
            ("en", EN_JSON),
            ("fr", FR_JSON),
            ("de", DE_JSON),
            ("es", ES_JSON),
        ] {
            let parsed: Result<Translations, _> = serde_json::from_str(raw);
            assert!(parsed.is_ok(), "Failed to parse {name}.json: {parsed:?}");
        }
    }

    #[test]
    fn test_parse_locale_code() {
        assert_eq!(parse_locale_code("fr_FR.UTF-8"), Some(Language::Fr));
        assert_eq!(parse_locale_code("de_CH.UTF-8"), Some(Language::De));
        assert_eq!(parse_locale_code("es_ES.UTF-8"), Some(Language::Es));
        assert_eq!(parse_locale_code("en_US.UTF-8"), Some(Language::En));
        assert_eq!(parse_locale_code("C"), None);
        assert_eq!(parse_locale_code("ja_JP.UTF-8"), None);
    }
}
