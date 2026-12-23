//! Following the operating system's language until the person picks one.

/// The interface language for a locale tag such as `es-ES`, `es_ES.UTF-8` or `zh-Hant-TW`:
/// a code of [`super::LANGUAGES`], or `""` (English) when Pliego has no catalog for it.
pub fn from_locale(tag: &str) -> &'static str {
    let tag = tag.split(['.', '@', ':']).next().unwrap_or("").to_ascii_lowercase();
    let mut parts = tag.split(['-', '_']);
    let language = match parts.next().unwrap_or("") {
        "no" | "nn" => "nb",
        "iw" => "he",
        "in" => "id",
        "mo" => "ro",
        "pt" => "pt-br",
        "zh" => {
            let subtags: Vec<&str> = parts.collect();
            let traditional = subtags.contains(&"hant") || (!subtags.contains(&"hans") && subtags.iter().any(|s| matches!(*s, "tw" | "hk" | "mo")));
            if traditional { "zh-tw" } else { "zh" }
        }
        other => other,
    };
    super::LANGUAGES.iter().map(|(code, _)| *code).find(|code| !code.is_empty() && *code == language).unwrap_or("")
}

/// The language the system asks for, as a code of [`super::LANGUAGES`].
pub fn system_language() -> &'static str {
    let platform = || sys_locale::get_locale().filter(|tag| !tag.is_empty());
    // Linux and the BSDs name the language in variables; macOS and Windows have their own setting.
    let tag = if cfg!(any(target_os = "macos", target_os = "windows", target_arch = "wasm32")) {
        platform()
    } else {
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| std::env::var(name).ok()).find(|v| !v.is_empty()).or_else(platform)
    };
    from_locale(tag.as_deref().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::from_locale;
    use crate::UiState;

    #[test]
    fn locale_tags_pick_the_catalog() {
        for (tag, code) in [
            ("es-ES", "es"),
            ("es_ES.UTF-8", "es"),
            ("de_DE@euro", "de"),
            ("pt-PT", "pt-br"),
            ("zh-CN", "zh"),
            ("zh-Hans-TW", "zh"),
            ("zh-Hant", "zh-tw"),
            ("zh_HK.UTF-8", "zh-tw"),
            ("nn-NO", "nb"),
            ("iw", "he"),
            ("en-US", ""),
            ("C", ""),
            ("", ""),
            ("tlh", ""),
        ] {
            assert_eq!(from_locale(tag), code, "{tag}");
        }
    }

    #[test]
    fn preferences_follow_the_system_until_a_language_is_chosen() {
        // New preferences, and those saved before the choice was recorded with English showing.
        let mut ui = UiState::default();
        ui.follow_system_language("es");
        assert_eq!((ui.language.as_str(), ui.language_auto), ("es", Some(true)));
        // Saved while following: the next start follows again.
        let mut ui = UiState::from_preferences_json(&serde_json::to_vec(&ui).unwrap()).unwrap();
        ui.follow_system_language("fr");
        assert_eq!(ui.language, "fr");

        // A language picked before the choice was recorded stays.
        let mut ui = UiState::from_preferences_json(br#"{"language":"de"}"#).unwrap();
        ui.follow_system_language("es");
        assert_eq!(ui.language, "de");

        // English picked on purpose stays.
        let mut ui = UiState { language_auto: Some(false), ..UiState::default() };
        ui.follow_system_language("es");
        assert_eq!(ui.language, "");
    }
}
