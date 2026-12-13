use std::sync::{LazyLock, OnceLock};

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
static LOCAL: OnceLock<(&'static str, Bundle)> = OnceLock::new();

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
    bundle
}

pub fn init() {
    let catalog = resolve(sys_locale::get_locales());
    if catalog.0 != "en" {
        LOCAL.get_or_init(|| (catalog.0, bundle(catalog)));
    }
}

pub fn locale() -> &'static str {
    LOCAL.get().map_or("en", |(tag, _)| tag)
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
    LOCAL
        .get()
        .and_then(|(_, bundle)| lookup(bundle, key, args))
        .or_else(|| lookup(&ENGLISH, key, args))
        .unwrap_or_else(|| key.to_owned())
}

pub fn tr(key: &str) -> String {
    translate(key, None)
}

pub fn counted(key: &str, count: usize) -> String {
    let mut args = FluentArgs::new();
    args.set("count", count);
    translate(key, Some(&args))
}

pub fn shelf_title(folder: &str, kind: &str) -> String {
    let mut args = FluentArgs::new();
    args.set("folder", folder);
    args.set("kind", tr(kind));
    translate("shelf-title", Some(&args))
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
    fn all_catalogs_format_the_same_messages_without_fallback() {
        fn keys(source: &str) -> std::collections::BTreeSet<&str> {
            source
                .lines()
                .filter_map(|line| line.split_once(" =").map(|(key, _)| key))
                .collect()
        }
        let expected = keys(CATALOGS[0].1);
        for &(tag, source) in CATALOGS {
            assert_eq!(resolve([tag]).0, tag);
            assert_eq!(keys(source), expected, "{tag}");
            let bundle = bundle((tag, source));
            for &key in &expected {
                let mut args = FluentArgs::new();
                match key {
                    "shelf-title" => {
                        args.set("folder", "Desktop");
                        args.set("kind", "Images");
                    }
                    "item-count" | "skipped" | "drag-selected" => args.set("count", 3),
                    _ => {}
                }
                let value =
                    lookup(&bundle, key, Some(&args)).unwrap_or_else(|| panic!("{tag}: {key}"));
                assert!(!value.trim().is_empty(), "{tag}: {key}");
            }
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
    fn localizes_counts_and_keeps_folder_names_literal() {
        let german = bundle(resolve(["de-AT"]));
        let mut args = FluentArgs::new();
        args.set("count", 1);
        assert_eq!(
            lookup(&german, "item-count", Some(&args)).unwrap(),
            "1 Objekt"
        );
        args.set("count", 2);
        assert_eq!(
            lookup(&german, "item-count", Some(&args)).unwrap(),
            "2 Objekte"
        );
        args.set("folder", "Desktop");
        args.set("kind", lookup(&german, "images", None).unwrap());
        assert_eq!(
            lookup(&german, "shelf-title", Some(&args)).unwrap(),
            "Desktop Bilder"
        );
    }
}
