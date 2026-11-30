//! Language regressions.

use super::*;

#[test]
fn tray_id_is_unique_to_app() {
    assert_eq!(TRAY_ID, "agent-party");
    assert_ne!(TRAY_ID, "main");
}

#[test]
fn tray_lists_switch_apps_in_sidebar_order_without_additive_apps() {
    let names: Vec<&str> = TRAY_APPS.iter().map(app_display_name).collect();
    assert_eq!(
        names,
        [
            "Claude Code",
            "Claude Desktop",
            "Codex",
            "Gemini CLI",
            "Grok Build"
        ]
    );
    for app in TRAY_APPS {
        assert!(!app.spec().additive, "{app:?} 是累加式应用，不进托盘");
    }
}

#[test]
fn locale_maps_traditional_chinese_variants_to_zh_tw() {
    for locale in [
        "zh-TW",
        "zh-HK",
        "zh-MO",
        "zh-Hant",
        "zh-Hant-TW",
        "zh-hant-hk",
    ] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "zh-TW",
            "expected {locale} -> zh-TW"
        );
    }
}

#[test]
fn locale_maps_simplified_chinese_variants_to_zh() {
    for locale in ["zh", "zh-CN", "zh-SG", "zh-Hans", "zh-Hans-CN"] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "zh",
            "expected {locale} -> zh"
        );
    }
}

#[test]
fn locale_matches_language_and_chinese_region_boundaries() {
    for locale in ["zha", "zhb-CN", "jam", "trv-TW"] {
        assert_eq!(map_locale_to_tray_language(locale), "en", "{locale}");
    }
    for locale in ["zh-TW-u-nu-hanidec", "zh-Hant-TW", "zh-HK"] {
        assert_eq!(map_locale_to_tray_language(locale), "zh-TW", "{locale}");
    }
    for locale in ["zh-hantx", "zh-hkx"] {
        assert_eq!(map_locale_to_tray_language(locale), "zh", "{locale}");
    }
}

#[test]
fn locale_maps_without_matching_other_language_subtags() {
    let cases: [(&str, &str, &[&str], &[&str]); 3] = [
        (
            "locale_maps_korean_without_matching_other_language_subtags",
            "ko",
            &["ko", "ko-KR", "ko-KP", "KO-kr"],
            &["kok", "kok-IN", "kos"],
        ),
        // 卢森尼亚语 rue、Rupuni 等以 ru 开头但不是俄语，按不支持的语言回落英文
        (
            "locale_maps_russian_without_matching_other_language_subtags",
            "ru",
            &["ru", "ru-RU", "ru-UA", "RU-ru"],
            &["rue", "rue-UA", "rup"],
        ),
        // 下索布语 dsb、Delaware 语 del 等不是德语，按不支持的语言回落英文
        (
            "locale_maps_german_without_matching_other_language_subtags",
            "de",
            &["de", "de-DE", "de-AT", "de-CH", "DE-de"],
            &["dsb", "del", "den-CA"],
        ),
    ];
    for (case, language, locales, unrelated) in cases {
        for locale in locales {
            assert_eq!(
                map_locale_to_tray_language(locale),
                language,
                "{case}: {locale}"
            );
        }
        for locale in unrelated {
            assert_eq!(
                map_locale_to_tray_language(locale),
                "en",
                "{case}: {locale}"
            );
        }
    }
}

#[test]
fn locale_maps_japanese_and_english() {
    assert_eq!(map_locale_to_tray_language("ko-KR"), "ko");
    assert_eq!(map_locale_to_tray_language("ko"), "ko");
    assert_eq!(map_locale_to_tray_language("tr-TR"), "tr");
    assert_eq!(map_locale_to_tray_language("tr"), "tr");
    assert_eq!(map_locale_to_tray_language("ja-JP"), "ja");
    assert_eq!(map_locale_to_tray_language("ja"), "ja");
    assert_eq!(map_locale_to_tray_language("en-US"), "en");
    assert_eq!(map_locale_to_tray_language("en"), "en");
}

#[test]
fn locale_unknown_falls_back_to_en() {
    // 与前端 getInitialLanguage 保持一致：认不出的语言用英文，区域为空才用默认的 zh。
    for locale in ["it-IT", "fr", "es-ES"] {
        assert_eq!(
            map_locale_to_tray_language(locale),
            "en",
            "expected {locale} -> en"
        );
    }
    assert_eq!(map_locale_to_tray_language(""), "zh");
}

#[test]
fn mode_names_follow_the_v7_terms_in_every_language() {
    let zh = zh();
    assert_eq!(
        (zh.header_direct, zh.mode_route, zh.mode_stack),
        ("直连", "路由", "聚合")
    );
    assert_eq!(zh.header_failover, "路由 · 故障转移开启中");
    let tw = TrayTexts::from_language("zh-TW");
    assert_eq!((tw.header_direct, tw.mode_stack), ("直連", "聚合"));
    let en = en();
    assert_eq!(
        (en.header_direct, en.mode_route, en.mode_stack),
        ("Direct", "Routing", "Aggregation")
    );
    let ja = TrayTexts::from_language("ja");
    assert_eq!(ja.mode_route, "ルーティング");
    for texts in [zh, tw, en, ja] {
        // 托盘不用 emoji 表达状态（Windows 菜单里彩色 emoji 会变成单色轮廓）。
        for text in [
            texts.almost_out,
            texts.needs_attention,
            texts.official_blocked_suffix,
        ] {
            assert!(text.chars().all(|c| (c as u32) < 0x1F000), "{text}");
        }
    }
}
