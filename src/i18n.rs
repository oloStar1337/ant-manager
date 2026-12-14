//! Локализация интерфейса (русский / английский) и автоопределение языка Windows.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Ru,
    En,
}

impl Lang {
    /// Определяет язык из конфига: `"ru"`, `"en"` или `"auto"` (язык системы Windows).
    pub fn from_config(val: &str) -> Self {
        match val.trim().to_ascii_lowercase().as_str() {
            "ru" => Self::Ru,
            "en" => Self::En,
            _ => Self::detect_system(),
        }
    }

    #[cfg(windows)]
    pub fn detect_system() -> Self {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // LANG_RUSSIAN = 0x19 (младшие 10 бит LANGID)
        let primary = unsafe { GetUserDefaultUILanguage() } & 0x03FF;
        if primary == 0x19 {
            Self::Ru
        } else {
            Self::En
        }
    }

    #[cfg(not(windows))]
    pub fn detect_system() -> Self {
        Self::En
    }
}

/// Возвращает русскую или английскую строку в зависимости от `lang`.
#[inline]
pub fn tr<'a>(lang: Lang, ru: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_config_parses_explicit_languages() {
        assert_eq!(Lang::from_config("ru"), Lang::Ru);
        assert_eq!(Lang::from_config("EN"), Lang::En);
        assert_eq!(Lang::from_config(" en "), Lang::En);
    }

    #[test]
    fn tr_selects_requested_variant() {
        assert_eq!(tr(Lang::Ru, "Настройки", "Settings"), "Настройки");
        assert_eq!(tr(Lang::En, "Настройки", "Settings"), "Settings");
    }
}
