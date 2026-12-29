use std::sync::{LazyLock, RwLock};

use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use unic_langid::LanguageIdentifier;

type Bundle = FluentBundle<FluentResource>;
type Catalog = (&'static str, &'static str);

macro_rules! catalogs {
    ($($tag:literal),+ $(,)?) => {
        &[$(($tag, include_str!(concat!("../locales/", $tag, ".ftl")))),+]
    };
}

const CATALOGS: &[Catalog] = catalogs![
    "en", "ar", "bn", "cs", "da", "de", "el", "es", "fa", "fi", "fr", "he", "hi", "hu", "id", "it",
    "ja", "ko", "ms", "nb", "nl", "pl", "pt", "pt-PT", "ro", "ru", "sv", "th", "tr", "uk", "ur",
    "vi", "zh", "zh-TW"
];
static ENGLISH: LazyLock<Bundle> = LazyLock::new(|| bundle(CATALOGS[0]));
fn with_language<R>(f: impl FnOnce(&RwLock<Language>) -> R) -> R {
    const DEFAULT: Language = Language {
        tag: "en",
        translations: None,
    };
    #[cfg(not(test))]
    {
        static LOCAL: RwLock<Language> = RwLock::new(DEFAULT);
        f(&LOCAL)
    }
    #[cfg(test)]
    {
        // Parallel GPUI tests each run their own application on a separate thread.
        thread_local! {
            static LOCAL: RwLock<Language> = const { RwLock::new(DEFAULT) };
        }
        LOCAL.with(f)
    }
}

struct Language {
    tag: &'static str,
    translations: Option<Bundle>,
}

impl Language {
    fn new(preference: &str) -> Self {
        let catalog =
            resolve(std::iter::once(preference.to_owned()).chain(sys_locale::get_locales()));
        Self {
            tag: catalog.0,
            translations: (catalog.0 != "en").then(|| bundle(catalog)),
        }
    }

    fn translate(&self, key: &str, args: Option<&FluentArgs>) -> String {
        self.translations
            .as_ref()
            .and_then(|bundle| lookup(bundle, key, args))
            .or_else(|| lookup(&ENGLISH, key, args))
            .unwrap_or_else(|| key.to_owned())
    }
}

fn resolve(preferences: impl IntoIterator<Item = impl AsRef<str>>) -> Catalog {
    for preference in preferences {
        let tag = preference.as_ref().replace('_', "-");
        let base = tag.split_once("-u-").map_or(tag.as_str(), |(base, _)| base);
        let Ok(locale) = base.parse::<LanguageIdentifier>() else {
            continue;
        };
        let script = locale.script.as_ref().map(|s| s.as_str());
        let region = locale.region.as_ref().map(|r| r.as_str());
        let language = match locale.language.as_str() {
            "zh" if script == Some("Hant")
                || (script.is_none() && matches!(region, Some("HK" | "TW" | "MO"))) =>
            {
                "zh-TW"
            }
            "pt" if region == Some("PT") => "pt-PT",
            "no" => "nb",
            "iw" => "he",
            "in" => "id",
            other => other,
        };
        if let Some(&catalog) = CATALOGS.iter().find(|(tag, _)| *tag == language) {
            return catalog;
        }
    }
    CATALOGS[0]
}

fn is_rtl(tag: &str) -> bool {
    matches!(tag, "ar" | "fa" | "he" | "ur")
}

fn bundle((tag, source): Catalog) -> Bundle {
    let locale = tag.parse().expect("invalid bundled locale");
    let mut bundle = Bundle::new_concurrent(vec![locale]);
    bundle.set_use_isolating(is_rtl(tag));
    let resource = FluentResource::try_new(source.to_owned()).expect("invalid translation");
    bundle.add_resource(resource).expect("duplicate message");
    let archive = match tag {
        "en" => concat!(
            include_str!("../locales/archives.en.ftl"),
            "\n",
            include_str!("../locales/menu.en.ftl"),
            "\n",
            include_str!("../locales/flow.en.ftl"),
            "\n",
            include_str!("../locales/explore.en.ftl")
        ),
        "de" => concat!(
            include_str!("../locales/archives.de.ftl"),
            "\n",
            include_str!("../locales/menu.de.ftl"),
            "\n",
            include_str!("../locales/flow.de.ftl"),
            "\n",
            include_str!("../locales/explore.de.ftl")
        ),
        "fa" => concat!(
            include_str!("../locales/archives.fa.ftl"),
            "\n",
            include_str!("../locales/menu.fa.ftl"),
            "\n",
            include_str!("../locales/flow.fa.ftl"),
            "\n",
            include_str!("../locales/explore.fa.ftl")
        ),
        _ => return bundle,
    };
    bundle
        .add_resource(
            FluentResource::try_new(archive.to_owned()).expect("invalid archive translations"),
        )
        .expect("duplicate archive message");
    bundle
}

#[cfg(all(test, local_model))]
pub fn system_locale() -> &'static str {
    resolve(sys_locale::get_locales()).0
}

pub fn init() {
    #[cfg(target_os = "macos")]
    set_language(&crate::settings::activation::Activation::load().language);
    #[cfg(not(target_os = "macos"))]
    set_language("");
}

pub fn set_language(preference: &str) {
    let next = Language::new(preference);
    with_language(|language| *language.write().unwrap() = next);
}

pub fn locale() -> &'static str {
    with_language(|language| language.read().unwrap().tag)
}

pub fn rtl() -> bool {
    is_rtl(locale())
}

fn lookup(bundle: &Bundle, key: &str, args: Option<&FluentArgs>) -> Option<String> {
    let pattern = bundle.get_message(key)?.value()?;
    let mut errors = Vec::new();
    let value = bundle.format_pattern(pattern, args, &mut errors);
    errors.is_empty().then(|| value.into_owned())
}

fn translate(key: &str, args: Option<&FluentArgs>) -> String {
    with_language(|language| language.read().unwrap().translate(key, args))
}

pub fn tr(key: &str) -> String {
    translate(key, None)
}

pub(crate) fn selection_count(selected: usize, total: usize) -> String {
    let mut args = FluentArgs::new();
    args.set("count", selected);
    args.set("total", total);
    translate("bulk-count", Some(&args))
}

pub(crate) fn tour_label(key: &str, values: &[(&str, String)]) -> String {
    let mut args = FluentArgs::new();
    for (name, value) in values {
        args.set(*name, value.as_str());
    }
    translate(key, Some(&args))
}

pub fn counted(key: &str, count: usize) -> String {
    let mut args = FluentArgs::new();
    args.set("count", count);
    translate(key, Some(&args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_system_preferences_and_falls_back_to_english() {
        assert_eq!(resolve(["xx", "de_AT", "en"]).0, "de");
        assert_eq!(resolve(["fa-IR-u-nu-latn", "de"]).0, "fa");
        assert_eq!(resolve(["", "zz-ZZ"]).0, "en");
        assert_eq!(resolve(["en-GB", "de-DE"]).0, "en");
        assert_eq!(resolve(["pt-BR"]).0, "pt");
        assert_eq!(resolve(["pt-PT"]).0, "pt-PT");
        assert_eq!(resolve(["no-NO"]).0, "nb");
    }

    #[test]
    fn distinguishes_traditional_and_simplified_chinese() {
        for tag in ["zh-Hant", "zh-HK", "zh_MO", "zh-TW", "zh-Hant-CN"] {
            assert_eq!(resolve([tag]).0, "zh-TW");
        }
        for tag in ["zh", "zh-CN", "zh-SG", "zh-Hans-TW"] {
            assert_eq!(resolve([tag]).0, "zh");
        }
    }

    #[test]
    fn parallel_test_apps_keep_their_own_layout_direction() {
        set_language("en");
        std::thread::spawn(|| {
            set_language("fa");
            assert!(rtl());
        })
        .join()
        .unwrap();
        assert_eq!(locale(), "en");
        assert!(!rtl());
    }

    #[test]
    fn language_changes_rebuild_labels_layout_and_system_default() {
        let current = RwLock::new(Language::new("de"));
        assert_eq!(
            current.read().unwrap().translate("general", None),
            "Allgemein"
        );
        *current.write().unwrap() = Language::new("ar");
        assert!(is_rtl(current.read().unwrap().tag));
        assert_eq!(current.read().unwrap().translate("general", None), "عام");
        *current.write().unwrap() = Language::new("en");
        assert_eq!(
            current.read().unwrap().translate("general", None),
            "General"
        );
        *current.write().unwrap() = Language::new("");
        assert_eq!(
            current.read().unwrap().tag,
            resolve(sys_locale::get_locales()).0
        );
    }

    fn keys(source: &str) -> std::collections::BTreeSet<&str> {
        source
            .lines()
            .filter(|line| !line.starts_with(char::is_whitespace))
            .filter_map(|line| line.split_once(" =").map(|(key, _)| key))
            .collect()
    }

    #[test]
    fn all_catalogs_format_the_same_messages_without_fallback() {
        let expected = keys(CATALOGS[0].1);
        for &(tag, source) in CATALOGS {
            assert_eq!(resolve([tag]).0, tag);
            assert_eq!(keys(source), expected, "{tag}");
            let bundle = bundle((tag, source));
            for &key in &expected {
                let mut args = FluentArgs::new();
                match key {
                    "setup-selected" | "tour-explore-ui-position" => {
                        args.set("current", 2);
                        args.set("count", 2);
                        args.set("total", 17);
                    }
                    "file-count"
                    | "item-count"
                    | "skipped"
                    | "drag-selected"
                    | "tour-explore-ui-count" => args.set("count", 3),
                    _ => {}
                }
                let value =
                    lookup(&bundle, key, Some(&args)).unwrap_or_else(|| panic!("{tag}: {key}"));
                assert!(!value.trim().is_empty(), "{tag}: {key}");
            }
        }
    }

    #[test]
    fn archive_messages_format_including_rtl_and_fallback() {
        for language in ["en", "fa", "de", "fr"] {
            let strings = Language::new(language);
            for key in keys(concat!(
                include_str!("../locales/archives.en.ftl"),
                "\n",
                include_str!("../locales/menu.en.ftl"),
                "\n",
                include_str!("../locales/flow.en.ftl"),
                "\n",
                include_str!("../locales/explore.en.ftl")
            )) {
                let mut args = FluentArgs::new();
                args.set("count", 3);
                args.set("total", 100);
                args.set("current", 2);
                args.set("name", "Test");
                let value = strings.translate(key, Some(&args));
                assert_ne!(value, key);
                if key == "rename-example" {
                    assert!(value.contains("\n\n"), "{language}: {value}");
                }
                if matches!(language, "fa" | "de") {
                    assert!(
                        lookup(strings.translations.as_ref().unwrap(), key, Some(&args)).is_some()
                    );
                }
            }
        }
    }

    #[test]
    fn bulk_controls_name_their_scope_and_count_in_each_locale() {
        let mut args = FluentArgs::new();
        args.set("count", 2);
        args.set("total", 100);
        args.set("current", 2);
        args.set("name", "Test");
        for (locale, all, clear, filtered, count) in [
            (
                "en",
                "Select all",
                "Deselect all",
                "Select results",
                "2 of 100",
            ),
            (
                "de",
                "Alle auswählen",
                "Alle abwählen",
                "Treffer auswählen",
                "2 von 100",
            ),
            (
                "fa",
                "انتخاب همه",
                "لغو انتخاب همه",
                "انتخاب نتایج",
                "2 از 100",
            ),
        ] {
            let strings = Language::new(locale);
            assert_eq!(strings.translate("bulk-select", None), all);
            assert_eq!(strings.translate("bulk-clear", None), clear);
            assert_eq!(strings.translate("bulk-results", None), filtered);
            let value = strings.translate("bulk-count", Some(&args));
            assert_eq!(value.contains('\u{2068}'), is_rtl(locale));
            assert_eq!(value.replace(['\u{2068}', '\u{2069}'], ""), count);
        }
    }

    #[test]
    fn handles_plural_categories_beyond_singular_and_plural() {
        let polish = bundle(resolve(["pl"]));
        for (n, expected) in [
            (1, "1 element"),
            (2, "2 elementy"),
            (12, "12 elementów"),
            (22, "22 elementy"),
        ] {
            let mut args = FluentArgs::new();
            args.set("count", n);
            assert_eq!(
                lookup(&polish, "item-count", Some(&args)).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn file_titles_follow_the_app_language_and_plural_rules() {
        for (locale, count, expected) in [
            ("de-AT", 1, "1 Datei"),
            ("de", 4, "4 Dateien"),
            ("en", 1, "1 file"),
            ("pl", 2, "2 pliki"),
            ("pl", 12, "12 plików"),
        ] {
            let mut args = FluentArgs::new();
            args.set("count", count);
            assert_eq!(
                lookup(&bundle(resolve([locale])), "file-count", Some(&args)).unwrap(),
                expected
            );
        }
    }
}
