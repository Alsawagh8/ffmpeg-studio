//! UI localization: Arabic (RTL), English, Simplified Chinese, Traditional Chinese.
//!
//! Translator credits:
//! - 简体中文 / Simplified Chinese: Cheungyung Ngai <cheungyungngai@gmail.com>
//! - 繁體中文 / Traditional Chinese: Cheungyung Ngai <cheungyungngai@gmail.com>

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ar,
    En,
    ZhCn,
    ZhTw,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ar => "ar",
            Lang::En => "en",
            Lang::ZhCn => "zh_CN",
            Lang::ZhTw => "zh_TW",
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Lang::Ar)
    }

    /// Parse a locale tag such as `zh_CN`, `zh-Hans`, `zh_TW.UTF-8`, `zh-Hant-HK`.
    fn from_tag(tag: &str) -> Option<Lang> {
        let t = tag.trim().to_lowercase().replace('_', "-");
        let mut parts = t.split(['-', '.', '@']);
        match parts.next()? {
            "ar" => Some(Lang::Ar),
            "en" => Some(Lang::En),
            "zh" | "cmn" => {
                for p in parts {
                    if matches!(p, "tw" | "hk" | "mo" | "hant" | "traditional") {
                        return Some(Lang::ZhTw);
                    }
                    if matches!(p, "cn" | "sg" | "hans" | "simplified") {
                        return Some(Lang::ZhCn);
                    }
                }
                // Default when only `zh` is given: Simplified Chinese.
                Some(Lang::ZhCn)
            }
            _ => None,
        }
    }
}

/// Currently active UI language, resolved once from settings / system locale.
pub fn current_lang() -> Lang {
    static LANG: std::sync::OnceLock<Lang> = std::sync::OnceLock::new();
    *LANG.get_or_init(|| {
        let pref = crate::load_user_settings().1;
        match pref.as_str() {
            "ar" => return Lang::Ar,
            "en" => return Lang::En,
            "zh_CN" | "zh-CN" | "zh_Hans" | "zh-Hans" => return Lang::ZhCn,
            "zh_TW" | "zh-TW" | "zh_Hant" | "zh-Hant" => return Lang::ZhTw,
            _ => {}
        }
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(val) = std::env::var(var) {
                if val.trim().is_empty() || val.trim().eq_ignore_ascii_case("c") || val.trim().eq_ignore_ascii_case("posix") {
                    continue;
                }
                if let Some(l) = Lang::from_tag(&val) {
                    return l;
                }
            }
        }
        for name in gtk::glib::language_names() {
            if name.eq_ignore_ascii_case("c") || name.eq_ignore_ascii_case("posix") || name.is_empty() {
                continue;
            }
            if let Some(l) = Lang::from_tag(&name) {
                return l;
            }
        }
        Lang::En
    })
}

pub fn is_rtl() -> bool {
    current_lang().is_rtl()
}

/// Pick the localized string for the active UI language.
pub fn t(ar: &'static str, en: &'static str, zh_cn: &'static str, zh_tw: &'static str) -> &'static str {
    match current_lang() {
        Lang::Ar => ar,
        Lang::En => en,
        Lang::ZhCn => zh_cn,
        Lang::ZhTw => zh_tw,
    }
}

/// Localized `format!`: selects the format literal for the active language, then formats.
#[macro_export]
macro_rules! tf {
    ($ar:literal, $en:literal, $zh_cn:literal, $zh_tw:literal $(, $arg:expr)* $(,)?) => {
        match $crate::current_lang() {
            $crate::Lang::Ar => format!($ar $(, $arg)*),
            $crate::Lang::En => format!($en $(, $arg)*),
            $crate::Lang::ZhCn => format!($zh_cn $(, $arg)*),
            $crate::Lang::ZhTw => format!($zh_tw $(, $arg)*),
        }
    };
}
