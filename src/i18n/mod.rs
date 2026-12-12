//! Embedded Fluent (`.ftl`) localization for `fr`, `en`, `es`, `de`, `it`.
//!
//! All 5 translation catalogs are embedded at compile time via `include_str!`,
//! enabling immediate language switching with zero external runtime files.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

const FTL_FR: &str = include_str!("../../locales/fr.ftl");
const FTL_EN: &str = include_str!("../../locales/en.ftl");
const FTL_ES: &str = include_str!("../../locales/es.ftl");
const FTL_DE: &str = include_str!("../../locales/de.ftl");
const FTL_IT: &str = include_str!("../../locales/it.ftl");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    Fr,
    En,
    Es,
    De,
    It,
}

impl Language {
    pub const ALL: [Self; 5] = [Self::Fr, Self::En, Self::Es, Self::De, Self::It];

    pub fn code(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
            Self::Es => "es",
            Self::De => "de",
            Self::It => "it",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Fr => "Français",
            Self::En => "English",
            Self::Es => "Español",
            Self::De => "Deutsch",
            Self::It => "Italiano",
        }
    }

    pub fn ftl_source(self) -> &'static str {
        match self {
            Self::Fr => FTL_FR,
            Self::En => FTL_EN,
            Self::Es => FTL_ES,
            Self::De => FTL_DE,
            Self::It => FTL_IT,
        }
    }

    /// Detects the best supported language from the OS locale (falls back to `En`).
    pub fn detect_os() -> Self {
        let Some(locale) = sys_locale::get_locale() else {
            return Self::En;
        };
        let primary = locale
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match primary.as_str() {
            "fr" => Self::Fr,
            "es" => Self::Es,
            "de" => Self::De,
            "it" => Self::It,
            _ => Self::En,
        }
    }
}

pub struct Translator {
    language: Language,
    bundle: FluentBundle<FluentResource>,
    fallback_en: FluentBundle<FluentResource>,
}

impl Translator {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            bundle: build_bundle(language),
            fallback_en: build_bundle(Language::En),
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn set_language(&mut self, language: Language) {
        if self.language != language {
            self.language = language;
            self.bundle = build_bundle(language);
        }
    }

    /// Looks up a simple translation key without interpolation arguments.
    pub fn t(&self, key: &str) -> String {
        self.t_args(key, &[])
    }

    /// Looks up a translation key with named string arguments.
    pub fn t_args(&self, key: &str, pairs: &[(&str, String)]) -> String {
        let mut args = FluentArgs::new();
        for (k, v) in pairs {
            args.set(*k, FluentValue::from(v.as_str()));
        }
        let args_opt = if pairs.is_empty() { None } else { Some(&args) };

        if let Some(text) = format_from_bundle(&self.bundle, key, args_opt) {
            return text;
        }
        if let Some(text) = format_from_bundle(&self.fallback_en, key, args_opt) {
            return text;
        }
        key.to_string()
    }
}

fn build_bundle(lang: Language) -> FluentBundle<FluentResource> {
    let langid: LanguageIdentifier = lang.code().parse().expect("valid BCP-47 language code");
    let res = FluentResource::try_new(lang.ftl_source().to_string())
        .expect("embedded .ftl catalog must be valid Fluent syntax");
    let mut bundle = FluentBundle::new(vec![langid]);
    // Disable invisible Unicode bidi isolation characters around interpolated arguments.
    bundle.set_use_isolating(false);
    bundle
        .add_resource(res)
        .expect("embedded .ftl catalog must not contain duplicate keys");
    bundle
}

fn format_from_bundle(
    bundle: &FluentBundle<FluentResource>,
    key: &str,
    args: Option<&FluentArgs<'_>>,
) -> Option<String> {
    let msg = bundle.get_message(key)?;
    let pattern = msg.value()?;
    let mut errors = Vec::new();
    Some(bundle.format_pattern(pattern, args, &mut errors).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn extract_keys(ftl: &str) -> BTreeSet<String> {
        ftl.lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    return None;
                }
                let (key, _) = trimmed.split_once('=')?;
                let key = key.trim();
                if key.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                    Some(key.to_string())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn all_five_languages_have_identical_keys_and_parse_cleanly() {
        let reference = extract_keys(Language::En.ftl_source());
        assert!(!reference.is_empty());

        for lang in Language::ALL {
            let bundle = build_bundle(lang);
            let keys = extract_keys(lang.ftl_source());
            let missing: Vec<&String> = reference.difference(&keys).collect();
            let extra: Vec<&String> = keys.difference(&reference).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "Locale `{}` mismatch: missing={missing:?}, extra={extra:?}",
                lang.code()
            );

            for key in &reference {
                assert!(
                    bundle.get_message(key).is_some(),
                    "Locale `{}` failed to resolve key `{key}`",
                    lang.code()
                );
            }
        }
    }

    #[test]
    fn live_language_switch_updates_translations() {
        let mut tr = Translator::new(Language::Fr);
        assert_eq!(tr.t("btn-sponsor"), "♥ Soutenir");
        tr.set_language(Language::En);
        assert_eq!(tr.t("btn-sponsor"), "♥ Sponsor");
        tr.set_language(Language::De);
        assert_eq!(tr.t("btn-sponsor"), "♥ Unterstützen");
    }
}
