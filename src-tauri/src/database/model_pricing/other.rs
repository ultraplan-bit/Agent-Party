//! 内置模型定价数据；金额单位为 USD / 百万 tokens。

use super::PricingRow;

pub(super) const PRICING: &[PricingRow] = &[
    // Grok 系列 (xAI)
    // 4.5/4.6/4.7 均为分档计价：prompt ≥200K 时单价翻倍（4/12，cached 亦翻倍）。
    // 本表无档位列，统一取基础档（<200K），与其它分档厂商口径一致
    ("grok-4.7", "Grok 4.7", "2", "6", "0.50", "0"),
    ("grok-4.6", "Grok 4.6", "2", "6", "0.50", "0"),
    ("grok-4.5", "Grok 4.5", "2", "6", "0.30", "0"),
    // Grok CLI 官方 OAuth 态 modelUsage 上报的内部别名。定价由
    // costUsdTicks（1 tick = 1e-10 USD）双轮实测反推：input/output 与
    // grok-4.5 同为 2/6，cache read 同为 0.30
    ("grok-4.5-build", "Grok 4.5 Build", "2", "6", "0.30", "0"),
    // grok-4.6-build 同理：查价层不剥 -build，且 grok- 不走前缀匹配，
    // 必须单独 seed，否则会话导入只能用 CLI 自报 total、分项成本为 0
    ("grok-4.6-build", "Grok 4.6 Build", "2", "6", "0.50", "0"),
    ("grok-4.7-build", "Grok 4.7 Build", "2", "6", "0.50", "0"),
    // docs.x.ai：Grok 4.7 Fast（仅 Cursor / Grok Build）<200k 档 $4 / $12，cached $1
    (
        "grok-4.7-build-fast",
        "Grok 4.7 Build Fast",
        "4",
        "12",
        "1",
        "0",
    ),
    ("grok-4.3", "Grok 4.3", "1.25", "2.50", "0.20", "0"),
    (
        "grok-4.20-0309-reasoning",
        "Grok 4.20 Reasoning",
        "1.25",
        "2.50",
        "0.20",
        "0",
    ),
    (
        "grok-4.20-0309-non-reasoning",
        "Grok 4.20",
        "1.25",
        "2.50",
        "0.20",
        "0",
    ),
    (
        "grok-4-1-fast-reasoning",
        "Grok 4.1 Fast Reasoning",
        "0.20",
        "0.50",
        "0.05",
        "0",
    ),
    (
        "grok-4-1-fast-non-reasoning",
        "Grok 4.1 Fast",
        "0.20",
        "0.50",
        "0.05",
        "0",
    ),
    ("grok-4", "Grok 4", "3", "15", "0.75", "0"),
    (
        "grok-code-fast-1",
        "Grok Build 0.1 (Code Fast Alias)",
        "1",
        "2",
        "0.20",
        "0",
    ),
    ("grok-build-0.1", "Grok Build 0.1", "1", "2", "0.20", "0"),
    ("grok-3", "Grok 3", "3", "15", "0.75", "0"),
    ("grok-3-mini", "Grok 3 Mini", "0.25", "0.50", "0.075", "0"),
    // Mistral 系列
    (
        "mistral-medium-3.5",
        "Mistral Medium 3.5",
        "1.50",
        "7.50",
        "0",
        "0",
    ),
    (
        "mistral-small-4",
        "Mistral Small 4",
        "0.10",
        "0.30",
        "0.01",
        "0",
    ),
    (
        "devstral-small-2-2512",
        "Devstral Small 2",
        "0.10",
        "0.30",
        "0.01",
        "0",
    ),
    (
        "magistral-small",
        "Magistral Small",
        "0.50",
        "1.50",
        "0",
        "0",
    ),
    ("codestral-2508", "Codestral", "0.30", "0.90", "0.03", "0"),
    (
        "devstral-small-1.1",
        "Devstral Small 1.1",
        "0.07",
        "0.28",
        "0.01",
        "0",
    ),
    ("devstral-2-2512", "Devstral 2", "0.40", "2", "0.04", "0"),
    (
        "devstral-medium",
        "Devstral Medium",
        "0.40",
        "2",
        "0.04",
        "0",
    ),
    (
        "mistral-large-3-2512",
        "Mistral Large 3",
        "0.50",
        "1.50",
        "0.05",
        "0",
    ),
    (
        "mistral-medium-3.1",
        "Mistral Medium 3.1",
        "0.40",
        "2",
        "0.04",
        "0",
    ),
    (
        "mistral-small-3.2-24b",
        "Mistral Small 3.2",
        "0.075",
        "0.20",
        "0.01",
        "0",
    ),
    ("magistral-medium", "Magistral Medium", "2", "5", "0", "0"),
    // Cohere 系列
    ("command-a", "Cohere Command A", "2.50", "10", "0", "0"),
    (
        "command-r-plus",
        "Cohere Command R+",
        "2.50",
        "10",
        "0",
        "0",
    ),
    ("command-r", "Cohere Command R", "0.15", "0.60", "0", "0"),
    // OpenAI 补充
    ("o3-pro", "OpenAI o3-pro", "20", "80", "0", "0"),
    ("o3-mini", "OpenAI o3-mini", "1.10", "4.40", "0.55", "0"),
    ("o1", "OpenAI o1", "15", "60", "7.50", "0"),
    ("o1-mini", "OpenAI o1-mini", "0.55", "2.20", "0.55", "0"),
    ("codex-mini", "Codex Mini", "0.75", "3", "0.025", "0"),
    ("gpt-5-mini", "GPT-5 Mini", "0.25", "2", "0.025", "0"),
    ("gpt-5-nano", "GPT-5 Nano", "0.05", "0.40", "0.005", "0"),
    // MiMo 2.6：2026-09-23 核对官方标准价格，单位 USD / 百万 tokens。
    (
        "mimo-v2.6-pro",
        "MiMo V2.6 Pro",
        "0.435",
        "0.87",
        "0.0036",
        "0",
    ),
    (
        "mimo-v2.6-flash",
        "MiMo V2.6 Flash",
        "0.14",
        "0.28",
        "0.0028",
        "0",
    ),
    (
        "mimo-v2.6-pro-ultraspeed",
        "MiMo V2.6 Pro UltraSpeed",
        "4.35",
        "8.7",
        "0.036",
        "0",
    ),
];
