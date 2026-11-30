//! 托盘语言文案、模板填充与显示名。

use crate::app_config::AppType;

/// 应用全称（产品名，不翻译）。用全称是为了把 Claude Code 和 Claude Desktop 分开。
pub(super) fn app_display_name(app: &AppType) -> &'static str {
    match app {
        AppType::Claude => "Claude Code",
        AppType::ClaudeDesktop => "Claude Desktop",
        AppType::Codex => "Codex",
        AppType::Gemini => "Gemini CLI",
        AppType::GrokBuild => "Grok Build",
        AppType::OpenCode => "OpenCode",
        AppType::OpenClaw => "OpenClaw",
        AppType::Hermes => "Hermes",
        AppType::Pi => "Pi",
        AppType::Mcode => "MiniMax Code",
        AppType::Kimi => "Kimi Code",
        AppType::Dsh => "DeepSeek Harness",
        AppType::WorkBuddy => "WorkBuddy",
        AppType::Agy => "Antigravity",
        AppType::Omp => "Oh My Pi",
        AppType::Copilot => "Copilot CLI",
    }
}

/// 托盘菜单文本（四语）。托盘文案不走前端的 i18n JSON；和界面同义的词照抄前端的译法。
///
/// 模板占位：`{app}` `{name}` `{port}` `{mode}` `{reason}` `{count}` `{value}` `{when}`；
/// 档名用 `{label}`，中文模板用 `{labelSp}`（档名以字母数字结尾时自动补一个空格）。
#[derive(Clone, Copy)]
pub struct TrayTexts {
    pub show_main: &'static str,
    pub open_project: &'static str,
    pub lightweight_mode: &'static str,
    pub quit: &'static str,
    /// 有应用在用路由服务时的「退出」：写明后果（客户端指回直连、路由服务停止，下次打开自动接回）。
    pub quit_stops_routing: &'static str,
    /// 自动更新已下好新版本时的菜单项：`{version}`
    pub install_update: &'static str,
    pub projects_label: &'static str,
    pub header_direct: &'static str,
    pub header_route: &'static str,
    pub header_failover: &'static str,
    pub header_stack: &'static str,
    /// 聚合子菜单标题，写出默认那家：`{name}`
    pub header_stack_default: &'static str,
    pub failover_note: &'static str,
    pub mode_route: &'static str,
    pub mode_stack: &'static str,
    pub needs_routing_suffix: &'static str,
    pub official_blocked_suffix: &'static str,
    pub open_app_page: &'static str,
    pub add_provider: &'static str,
    pub almost_out: &'static str,
    pub needs_attention: &'static str,
    pub problem_service_down: &'static str,
    pub problem_attach_failed: &'static str,
    pub problem_switch_failed: &'static str,
    pub problem_more: &'static str,
    /// 出问题时托盘图标的悬停提示：`{problem}` 是问题区第一条
    pub tooltip_problem: &'static str,
    /// 反馈行（灰字）：直连切换 / Claude Desktop 切换，`{app}` `{name}`
    pub feedback_switched: &'static str,
    /// 反馈行：聚合换默认
    pub feedback_stack_default: &'static str,
    /// 反馈行：应用项目
    pub feedback_profile: &'static str,
    pub tier_five_hour: &'static str,
    pub tier_weekly: &'static str,
    pub tier_fable: &'static str,
    pub tier_monthly: &'static str,
    pub tier_thirty_day: &'static str,
    pub tier_credits: &'static str,
    pub tier_gemini_pro: &'static str,
    pub tier_gemini_flash: &'static str,
    pub tier_gemini_flash_lite: &'static str,
    pub tier_premium: &'static str,
    pub tier_left: &'static str,
    pub tier_used: &'static str,
    pub tier_used_up: &'static str,
    pub balance: &'static str,
    pub plan_expired: &'static str,
    pub used_amount: &'static str,
    pub quota_failed: &'static str,
    pub quota_failed_login_expired: &'static str,
    pub quota_failed_token_refresh_pending: &'static str,
    pub reset_on_date: &'static str,
    pub reset_at_time: &'static str,
    /// chrono 格式串：重置日期
    pub date_format: &'static str,
    /// 按档的额度写已用百分比（设置里「额度显示」选了已用）；不是文案，跟着文案一起传下去
    pub quota_used: bool,
}

/// 将系统区域标识映射为托盘支持的语言码。
///
/// 镜像前端 `i18n/getInitialLanguage` 的判定顺序，确保首次安装
/// （`settings.language` 尚未写入）时托盘语言与界面语言一致：
/// 繁中系统（zh-TW/HK/MO/Hant）→ `zh-TW`，其余 zh → `zh`，
/// 日文 → `ja`，韩文 → `ko`，土耳其文 → `tr`，俄文 → `ru`，德文 → `de`，英文 → `en`，其他语言回退到 `en`，
/// 区域为空时回退到 `zh`（与前端默认一致）。
pub(super) fn map_locale_to_tray_language(locale: &str) -> &'static str {
    let locale = locale.to_lowercase();
    if locale == "zh" {
        "zh"
    } else if locale == "zh-tw"
        || locale.starts_with("zh-tw-")
        || locale == "zh-hk"
        || locale.starts_with("zh-hk-")
        || locale == "zh-mo"
        || locale.starts_with("zh-mo-")
        || locale == "zh-hant"
        || locale.starts_with("zh-hant-")
    {
        "zh-TW"
    } else if locale == "zh" || locale.starts_with("zh-") {
        "zh"
    } else if locale == "ja" || locale.starts_with("ja-") {
        "ja"
    } else if locale == "ko" || locale.starts_with("ko-") {
        "ko"
    } else if locale == "tr" || locale.starts_with("tr-") {
        "tr"
    } else if locale == "ru" || locale.starts_with("ru-") {
        "ru"
    } else if locale == "de" || locale.starts_with("de-") {
        "de"
    } else if locale.is_empty() {
        "zh"
    } else {
        "en"
    }
}

/// 读取系统区域并映射为托盘语言码；取不到区域时回退到 `zh`。
fn detect_system_tray_language() -> &'static str {
    sys_locale::get_locale()
        .as_deref()
        .map(map_locale_to_tray_language)
        .unwrap_or("zh")
}

impl TrayTexts {
    pub fn from_language(language: &str) -> Self {
        match language {
            "en" => Self {
                show_main: "Open Agent Party",
                open_project: "Open project repository",
                lightweight_mode: "Lightweight mode",
                quit: "Quit Agent Party",
                quit_stops_routing: "Quit Agent Party (stops the routing service)",
                install_update: "Restart to update to v{version}",
                projects_label: "Profiles",
                header_direct: "Direct",
                header_route: "Routing",
                header_failover: "Routing · Failover on",
                header_stack: "Aggregation · Default provider",
                header_stack_default: "Aggregation · Default: {name}",
                failover_note: "Picked from the queue automatically; change it on the app page",
                mode_route: "Routing",
                mode_stack: "Aggregation",
                needs_routing_suffix: " (needs routing)…",
                official_blocked_suffix: " (official plans don't go through routing)",
                open_app_page: "Open {app} page",
                add_provider: "Add provider…",
                almost_out: "almost out",
                needs_attention: "needs attention",
                problem_service_down: "The routing service isn't running (port {port})",
                problem_attach_failed:
                    "{app}: {mode} couldn't reconnect at startup; back to direct",
                problem_switch_failed: "{app} didn't switch: {reason}",
                problem_more: "{count} more issues — open Agent Party to see them",
                tooltip_problem: "Agent Party · Needs attention: {problem}",
                feedback_switched: "{app} switched to {name}. Restart {app} to apply",
                feedback_stack_default:
                    "{app}'s default provider is now {name}. Restart {app} to apply",
                feedback_profile: "Applied profile \u{201c}{name}\u{201d} to {app}",
                tier_five_hour: "5-hour",
                tier_weekly: "Weekly",
                tier_fable: "Fable",
                tier_monthly: "Monthly",
                tier_thirty_day: "30-day",
                tier_credits: "Credits",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{label} {value}% left",
                tier_used: "{label} {value}% used",
                tier_used_up: "{label} used up",
                balance: "Balance {value}",
                plan_expired: "Plan expired",
                used_amount: "Used {value}",
                quota_failed: "Quota unavailable",
                quota_failed_login_expired: "Quota unavailable: sign-in expired",
                quota_failed_token_refresh_pending: "Quota unavailable: token refresh pending",
                reset_on_date: "{label} quota resets {when}",
                reset_at_time: "{label} quota resets at {when}",
                date_format: "%b %-d",
                quota_used: false,
            },
            "ko" => Self {
                show_main: "Agent Party 열기",
                open_project: "프로젝트 저장소 열기",
                lightweight_mode: "경량 모드",
                quit: "Agent Party 종료",
                quit_stops_routing: "Agent Party 종료 (라우팅 서비스 중지)",
                install_update: "재시작하여 v{version}(으)로 업데이트",
                projects_label: "프로필",
                header_direct: "직접 연결",
                header_route: "라우팅",
                header_failover: "라우팅 · 장애 조치 켜짐",
                header_stack: "통합 · 기본 공급자",
                header_stack_default: "통합 · 기본값: {name}",
                failover_note: "대기열에서 자동으로 선택됩니다. 앱 페이지에서 변경하세요",
                mode_route: "라우팅",
                mode_stack: "통합",
                needs_routing_suffix: " (라우팅 필요)…",
                official_blocked_suffix: " (공식 요금제는 라우팅을 사용하지 않음)",
                open_app_page: "{app} 페이지 열기",
                add_provider: "공급자 추가…",
                almost_out: "거의 소진됨",
                needs_attention: "확인 필요",
                problem_service_down: "라우팅 서비스가 실행 중이 아닙니다 (포트 {port})",
                problem_attach_failed: "{app}: 이전 {mode} 연결에 실패하여 직접 연결로 돌아갔습니다",
                problem_switch_failed: "{app} 전환 실패: {reason}",
                problem_more: "문제 {count}개 더 있음 — Agent Party에서 확인하세요",
                tooltip_problem: "Agent Party · 확인 필요: {problem}",
                feedback_switched: "{app}의 공급자가 {name}(으)로 전환되었습니다. 적용하려면 {app}을(를) 다시 시작하세요",
                feedback_stack_default: "{app}의 기본 공급자가 {name}(으)로 변경되었습니다. 적용하려면 {app}을(를) 다시 시작하세요",
                feedback_profile: "{app}에 {name} 프로필을 적용했습니다",
                tier_five_hour: "5시간",
                tier_weekly: "주간",
                tier_fable: "Fable",
                tier_monthly: "월간",
                tier_thirty_day: "30일",
                tier_credits: "크레딧",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "프리미엄 요청",
                tier_left: "{label} {value}% 남음",
                tier_used: "{label} {value}% 사용",
                tier_used_up: "{label} 소진됨",
                balance: "잔액 {value}",
                plan_expired: "요금제 만료됨",
                used_amount: "{value} 사용",
                quota_failed: "할당량 조회 실패",
                quota_failed_login_expired: "할당량 조회 실패: 로그인 만료",
                quota_failed_token_refresh_pending: "할당량 조회 실패: 토큰 갱신 대기 중",
                reset_on_date: "{when}에 {label} 할당량 초기화",
                reset_at_time: "{when}에 {label} 할당량 초기화",
                date_format: "%-m월 %-d일",
                quota_used: false,
            },
            "de" => Self {
                show_main: "Agent Party öffnen",
                open_project: "Projekt-Repository öffnen",
                lightweight_mode: "Lightweight-Modus",
                quit: "Agent Party beenden",
                quit_stops_routing: "Agent Party beenden (Routing-Dienst wird gestoppt)",
                install_update: "Neu starten und auf v{version} aktualisieren",
                projects_label: "Profile",
                header_direct: "Direkt",
                header_route: "Routing",
                header_failover: "Routing · Failover aktiv",
                header_stack: "Aggregation · Standardanbieter",
                header_stack_default: "Aggregation · Standard: {name}",
                failover_note: "Wird automatisch aus der Warteschlange gewählt; änderbar auf der App-Seite",
                mode_route: "Routing",
                mode_stack: "Aggregation",
                needs_routing_suffix: " (benötigt Routing)…",
                official_blocked_suffix: " (offizielle Tarife laufen nicht über Routing)",
                open_app_page: "Seite von {app} öffnen",
                add_provider: "Anbieter hinzufügen…",
                almost_out: "fast aufgebraucht",
                needs_attention: "erfordert Aufmerksamkeit",
                problem_service_down: "Der Routing-Dienst läuft nicht (Port {port})",
                problem_attach_failed:
                    "{app}: {mode} konnte beim Start nicht wieder verbunden werden; zurück auf Direkt",
                problem_switch_failed: "{app} wurde nicht umgeschaltet: {reason}",
                problem_more: "{count} weitere Probleme – zum Ansehen Agent Party öffnen",
                tooltip_problem: "Agent Party · Erfordert Aufmerksamkeit: {problem}",
                feedback_switched: "{app} auf {name} umgeschaltet. {app} neu starten, um es zu übernehmen",
                feedback_stack_default:
                    "Standardanbieter von {app} ist jetzt {name}. {app} neu starten, um es zu übernehmen",
                feedback_profile: "Profil \u{201e}{name}\u{201c} auf {app} angewendet",
                tier_five_hour: "5 Stunden",
                tier_weekly: "Woche",
                tier_fable: "Fable",
                tier_monthly: "Monat",
                tier_thirty_day: "30 Tage",
                tier_credits: "Credits",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{label}: {value} % übrig",
                tier_used: "{label}: {value} % verbraucht",
                tier_used_up: "{label}: aufgebraucht",
                balance: "Guthaben {value}",
                plan_expired: "Tarif abgelaufen",
                used_amount: "{value} verbraucht",
                quota_failed: "Kontingent unbekannt",
                quota_failed_login_expired: "Kontingent unbekannt: Anmeldung abgelaufen",
                quota_failed_token_refresh_pending: "Kontingent unbekannt: Token-Aktualisierung ausstehend",
                reset_on_date: "Kontingent {label} wird am {when} zurückgesetzt",
                reset_at_time: "Kontingent {label} wird um {when} zurückgesetzt",
                date_format: "%-d.%-m.",
                quota_used: false,
            },
            "ru" => Self {
                show_main: "Открыть Agent Party",
                open_project: "Открыть репозиторий проекта",
                lightweight_mode: "Облегчённый режим",
                quit: "Выйти из Agent Party",
                quit_stops_routing: "Выйти из Agent Party (служба маршрутизации остановится)",
                install_update: "Перезапустить и обновить до v{version}",
                projects_label: "Профили",
                header_direct: "Напрямую",
                header_route: "Маршрутизация",
                header_failover: "Маршрутизация · резервное переключение включено",
                header_stack: "Агрегация · провайдер по умолчанию",
                header_stack_default: "Агрегация · по умолчанию: {name}",
                failover_note: "Выбирается из очереди автоматически; изменить можно на странице приложения",
                mode_route: "Маршрутизация",
                mode_stack: "Агрегация",
                needs_routing_suffix: " (нужна маршрутизация)…",
                official_blocked_suffix: " (официальные планы не идут через маршрутизацию)",
                open_app_page: "Открыть страницу {app}",
                add_provider: "Добавить провайдера…",
                almost_out: "почти исчерпано",
                needs_attention: "требует внимания",
                problem_service_down: "Служба маршрутизации не запущена (порт {port})",
                problem_attach_failed: "{app}: не удалось переподключить {mode} при запуске; включено прямое подключение",
                problem_switch_failed: "{app} не переключился: {reason}",
                problem_more: "Ещё проблем: {count} — откройте Agent Party, чтобы посмотреть",
                tooltip_problem: "Agent Party · Требует внимания: {problem}",
                feedback_switched: "{app} переключён на {name}. Перезапустите {app}, чтобы применить",
                feedback_stack_default: "Провайдер по умолчанию для {app} теперь {name}. Перезапустите {app}, чтобы применить",
                feedback_profile: "Профиль \u{00ab}{name}\u{00bb} применён к {app}",
                tier_five_hour: "5 часов",
                tier_weekly: "Неделя",
                tier_fable: "Fable",
                tier_monthly: "Месяц",
                tier_thirty_day: "30 дней",
                tier_credits: "Кредиты",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{label}: осталось {value}%",
                tier_used: "{label}: использовано {value}%",
                tier_used_up: "{label}: исчерпано",
                balance: "Баланс {value}",
                plan_expired: "Срок плана истёк",
                used_amount: "Использовано {value}",
                quota_failed: "Квота недоступна",
                quota_failed_login_expired: "Квота недоступна: срок входа истёк",
                quota_failed_token_refresh_pending: "Квота недоступна: ожидается обновление токена",
                reset_on_date: "Квота {label} сбросится {when}",
                reset_at_time: "Квота {label} сбросится в {when}",
                date_format: "%d.%m",
                quota_used: false,
            },
            "tr" => Self {
                show_main: "Agent Party'i aç",
                open_project: "Proje deposunu aç",
                lightweight_mode: "Hafif mod",
                quit: "Agent Party'ten çık",
                quit_stops_routing: "Agent Party'ten çık (yönlendirme hizmeti durur)",
                install_update: "Yeniden başlat ve v{version} sürümüne güncelle",
                projects_label: "Profiller",
                header_direct: "Doğrudan",
                header_route: "Yönlendirme",
                header_failover: "Yönlendirme · Yedek sağlayıcıya geçiş açık",
                header_stack: "Birleştirme · Varsayılan sağlayıcı",
                header_stack_default: "Birleştirme · Varsayılan: {name}",
                failover_note: "Kuyruktan otomatik seçilir; uygulama sayfasından değiştirebilirsiniz",
                mode_route: "Yönlendirme",
                mode_stack: "Birleştirme",
                needs_routing_suffix: " (yönlendirme gerekir)…",
                official_blocked_suffix: " (resmî abonelikler yönlendirmeyi kullanmaz)",
                open_app_page: "{app} sayfasını aç",
                add_provider: "Sağlayıcı ekle…",
                almost_out: "bitmek üzere",
                needs_attention: "ilgilenilmesi gerekiyor",
                problem_service_down: "Yönlendirme hizmeti çalışmıyor (port {port})",
                problem_attach_failed: "{app}: {mode} başlangıçta yeniden bağlanamadı; doğrudan bağlantıya dönüldü",
                problem_switch_failed: "{app} geçiş yapamadı: {reason}",
                problem_more: "{count} sorun daha var — görmek için Agent Party'i açın",
                tooltip_problem: "Agent Party · İlgilenilmesi gerekiyor: {problem}",
                feedback_switched: "{app}, {name} sağlayıcısına geçti. Uygulamak için {app} uygulamasını yeniden başlatın",
                feedback_stack_default: "{app} için varsayılan sağlayıcı artık {name}. Uygulamak için {app} uygulamasını yeniden başlatın",
                feedback_profile: "{name} profili {app} uygulamasına uygulandı",
                tier_five_hour: "5 saatlik",
                tier_weekly: "Haftalık",
                tier_fable: "Fable",
                tier_monthly: "Aylık",
                tier_thirty_day: "30 günlük",
                tier_credits: "Krediler",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{label} %{value} kaldı",
                tier_used: "{label} %{value} kullanıldı",
                tier_used_up: "{label} tükendi",
                balance: "Bakiye {value}",
                plan_expired: "Planın süresi doldu",
                used_amount: "Kullanılan: {value}",
                quota_failed: "Kota bilgisi alınamıyor",
                quota_failed_login_expired: "Kota bilgisi alınamıyor: oturumun süresi doldu",
                quota_failed_token_refresh_pending: "Kota bilgisi alınamıyor: token yenilenmesi bekleniyor",
                reset_on_date: "{label} kotası {when} tarihinde sıfırlanır",
                reset_at_time: "{label} kotası {when} saatinde sıfırlanır",
                date_format: "%d.%m",
                quota_used: false,
            },
            "ja" => Self {
                show_main: "Agent Party を開く",
                open_project: "プロジェクトのリポジトリを開く",
                lightweight_mode: "軽量モード",
                quit: "Agent Party を終了",
                quit_stops_routing: "Agent Party を終了（ルーティングサービスが停止します）",
                install_update: "再起動して v{version} に更新",
                projects_label: "プロファイル",
                header_direct: "直接接続",
                header_route: "ルーティング",
                header_failover: "ルーティング · フェイルオーバー有効",
                header_stack: "集約 · デフォルトのプロバイダー",
                header_stack_default: "集約 · デフォルト：{name}",
                failover_note: "キューの順に自動で選ばれます（変更はアプリのページで）",
                mode_route: "ルーティング",
                mode_stack: "集約",
                needs_routing_suffix: "（ルーティングが必要）…",
                official_blocked_suffix: "（公式サブスクリプションはルーティングを通りません）",
                open_app_page: "{app} のページを開く",
                add_provider: "プロバイダーを追加…",
                almost_out: "残りわずか",
                needs_attention: "対応が必要",
                problem_service_down: "ルーティングサービスが動いていません（ポート {port}）",
                problem_attach_failed: "{app}：前回の{mode}に再接続できず、直接接続に戻りました",
                problem_switch_failed: "{app} を切り替えられませんでした：{reason}",
                problem_more:
                    "ほかに {count} 件の問題があります。Agent Party を開いて確認してください",
                tooltip_problem: "Agent Party · 対応が必要：{problem}",
                feedback_switched:
                    "{app} を {name} に切り替えました。反映するには {app} を再起動してください",
                feedback_stack_default: "{app} のデフォルトのプロバイダーを {name} に変更しました。反映するには {app} を再起動してください",
                feedback_profile: "プロファイル「{name}」を {app} に適用しました",
                tier_five_hour: "5時間",
                tier_weekly: "週間",
                tier_fable: "Fable",
                tier_monthly: "月間",
                tier_thirty_day: "30日間",
                tier_credits: "クレジット",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{label} 残り {value}%",
                tier_used: "{label} 使用済み {value}%",
                tier_used_up: "{label} 使い切り",
                balance: "残高 {value}",
                plan_expired: "プラン期限切れ",
                used_amount: "使用 {value}",
                quota_failed: "残量を取得できません",
                quota_failed_login_expired: "残量を取得できません：ログインの期限切れ",
                quota_failed_token_refresh_pending: "残量を取得できません：トークンの更新待ち",
                reset_on_date: "{label}の枠は {when} にリセット",
                reset_at_time: "{label}の枠は {when} にリセット",
                date_format: "%-m月%-d日",
                quota_used: false,
            },
            "zh-TW" => Self {
                show_main: "開啟 Agent Party",
                open_project: "開啟專案儲存庫",
                lightweight_mode: "輕量模式",
                quit: "退出 Agent Party",
                quit_stops_routing: "退出 Agent Party（路由服務會停止）",
                install_update: "重新啟動並更新到 v{version}",
                projects_label: "設定方案",
                header_direct: "直連",
                header_route: "路由",
                header_failover: "路由 · 故障轉移開啟中",
                header_stack: "聚合 · 預設供應商",
                header_stack_default: "聚合 · 預設 {name}",
                failover_note: "依佇列自動選擇，要調整請到應用頁",
                mode_route: "路由",
                mode_stack: "聚合",
                needs_routing_suffix: "（需要路由）…",
                official_blocked_suffix: "（官方訂閱不經過路由）",
                open_app_page: "開啟 {app} 頁面",
                add_provider: "新增供應商…",
                almost_out: "快用完",
                needs_attention: "需要處理",
                problem_service_down: "路由服務沒在執行（連接埠 {port}）",
                problem_attach_failed: "{app}：上次的{mode}沒能接上，已回到直連",
                problem_switch_failed: "{app} 沒切換成功：{reason}",
                problem_more: "還有 {count} 個問題，開啟 Agent Party 查看",
                tooltip_problem: "Agent Party · 需要處理：{problem}",
                feedback_switched: "{app} 已切換到 {name}，重新啟動 {app} 後生效",
                feedback_stack_default: "{app} 的預設供應商改為 {name}，重新啟動 {app} 後生效",
                feedback_profile: "已把設定方案「{name}」套用到 {app}",
                tier_five_hour: "5 小時",
                tier_weekly: "每週",
                tier_fable: "Fable",
                tier_monthly: "每月",
                tier_thirty_day: "30 天",
                tier_credits: "額度",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{labelSp}剩餘 {value}%",
                tier_used: "{labelSp}已用 {value}%",
                tier_used_up: "{labelSp}已用完",
                balance: "餘額 {value}",
                plan_expired: "方案已過期",
                used_amount: "已使用 {value}",
                quota_failed: "額度查詢失敗",
                quota_failed_login_expired: "額度查詢失敗：登入已過期",
                quota_failed_token_refresh_pending: "額度查詢失敗：權杖待重新整理",
                reset_on_date: "{labelSp}額度 {when}重置",
                reset_at_time: "{labelSp}額度 {when} 重置",
                date_format: "%-m 月 %-d 日",
                quota_used: false,
            },
            _ => Self {
                show_main: "打开 Agent Party",
                open_project: "打开项目仓库",
                lightweight_mode: "轻量模式",
                quit: "退出 Agent Party",
                quit_stops_routing: "退出 Agent Party（路由服务会停止）",
                install_update: "重启并更新到 v{version}",
                projects_label: "配置方案",
                header_direct: "直连",
                header_route: "路由",
                header_failover: "路由 · 故障转移开启中",
                header_stack: "聚合 · 默认供应商",
                header_stack_default: "聚合 · 默认 {name}",
                failover_note: "按队列自动选择，要调整请到应用页",
                mode_route: "路由",
                mode_stack: "聚合",
                needs_routing_suffix: "（需要路由）…",
                official_blocked_suffix: "（官方订阅不经过路由）",
                open_app_page: "打开 {app} 页面",
                add_provider: "添加供应商…",
                almost_out: "快用完",
                needs_attention: "需要处理",
                problem_service_down: "路由服务没在运行（端口 {port}）",
                problem_attach_failed: "{app}：上次的{mode}没能接上，已回到直连",
                problem_switch_failed: "{app} 没切换成功：{reason}",
                problem_more: "还有 {count} 个问题，打开 Agent Party 查看",
                tooltip_problem: "Agent Party · 需要处理：{problem}",
                feedback_switched: "{app} 已切换到 {name}，重启 {app} 后生效",
                feedback_stack_default: "{app} 的默认供应商改为 {name}，重启 {app} 后生效",
                feedback_profile: "已把配置方案「{name}」用到 {app}",
                tier_five_hour: "5 小时",
                tier_weekly: "每周",
                tier_fable: "Fable",
                tier_monthly: "每月",
                tier_thirty_day: "30 天",
                tier_credits: "额度",
                tier_gemini_pro: "Pro",
                tier_gemini_flash: "Flash",
                tier_gemini_flash_lite: "Flash Lite",
                tier_premium: "Credits",
                tier_left: "{labelSp}剩余 {value}%",
                tier_used: "{labelSp}已用 {value}%",
                tier_used_up: "{labelSp}已用完",
                balance: "余额 {value}",
                plan_expired: "套餐已过期",
                used_amount: "已使用 {value}",
                quota_failed: "额度查询失败",
                quota_failed_login_expired: "额度查询失败：登录已过期",
                quota_failed_token_refresh_pending: "额度查询失败：令牌待刷新",
                reset_on_date: "{labelSp}额度 {when}重置",
                reset_at_time: "{labelSp}额度 {when} 重置",
                date_format: "%-m 月 %-d 日",
                quota_used: false,
            },
        }
    }

    /// 按设置里的语言取文案；没设过语言（首次安装）时按系统区域，而不是固定简体。
    pub(super) fn current() -> Self {
        let settings = crate::settings::get_settings();
        let language = match settings.language.as_deref() {
            Some(lang) => lang,
            None => detect_system_tray_language(),
        };
        Self {
            quota_used: settings.quota_shows_used(),
            ..Self::from_language(language)
        }
    }
}

/// 托盘用的语言：设置里的语言，没设过时按系统区域（托盘面板的文案也跟它走）。
pub(crate) fn tray_language() -> String {
    crate::settings::get_settings()
        .language
        .unwrap_or_else(|| detect_system_tray_language().to_string())
}

/// 按占位符填模板。
pub(super) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut text = template.to_string();
    for (key, value) in values {
        text = text.replace(&format!("{{{key}}}"), value);
    }
    text
}

/// 中文里档名以字母数字结尾（「Pro」「每周 Opus」）时，和后面的「剩余」隔一个空格。
pub(super) fn fill_label(template: &str, label: &str, extra: &[(&str, &str)]) -> String {
    let label_sp = if label.ends_with(|c: char| c.is_ascii_alphanumeric()) {
        format!("{label} ")
    } else {
        label.to_string()
    };
    let mut values = vec![("labelSp", label_sp.as_str()), ("label", label)];
    values.extend_from_slice(extra);
    fill(template, &values)
}

pub(super) fn truncate_chars(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
