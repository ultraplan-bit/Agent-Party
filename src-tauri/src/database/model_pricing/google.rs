//! 内置模型定价数据；金额单位为 USD / 百万 tokens。

use super::PricingRow;

pub(super) const PRICING: &[PricingRow] = &[
    // Gemini 4 系列
    // 来源：https://ai.google.dev/gemini-api/docs/pricing#gemini-4-neon
    // 标准档（Global）：输入 3.00 / 输出 15.00（含思考）/ 缓存读 0.15（仅隐式缓存，写入记 0），
    // 与 models.dev google/gemini-4-neon 一致。
    (
        "gemini-4-neon",
        "Gemini 4 Neon",
        "3.00",
        "15.00",
        "0.15",
        "0",
    ),
    // 来源：https://ai.google.dev/gemini-api/docs/pricing#gemini-4-argon
    // 录的是标准档介绍价（2026-10-15 抓取）：输入 2.00 / 输出 10.00 / 上下文缓存读 0.10
    // （缓存仅支持隐式，不支持显式写入，cache_creation 记 0，与其他 Gemini 条目口径一致）。
    // ⚠️ 介绍价 2026-11-30 到期，2026-12-01 起恢复挂牌价 4.00/20.00/0.20。
    // 到期后需走 seed + repair 双写改回；刻意不进 audit-ignore.json，
    // 由 /jason-update-model 审计的 A 段在到期后报出提醒，口径同 3.6/3.7/3.8 Flash。
    // 免费层级不可用；批量档（输入 1.00→2.00 / 输出 5.00→10.00）与 Flex 档不入表，
    // 仓库现有口径仅录标准档。
    (
        "gemini-4-argon",
        "Gemini 4 Argon",
        "2.00",
        "10.00",
        "0.10",
        "0",
    ),
    // Gemini 4 Carbon（2026-11-11 核对官方价页 + models.dev）：与 Argon 同口径录标准档介绍价
    // 2.00/10.00/0.10/0（仅支持隐式缓存）；2026-11-30 到期，2026-12-01 起恢复挂牌价
    // 4.00/20.00/0.20，刻意不进 audit-ignore.json。
    // 来源：https://ai.google.dev/gemini-api/docs/pricing#gemini-4-carbon
    (
        "gemini-4-carbon",
        "Gemini 4 Carbon",
        "2.00",
        "10.00",
        "0.10",
        "0",
    ),
    // Hydrogen executes Orchestrator steps; standard API-equivalent estimate, not plan quota.
    // https://aistudio.google.com/docs/pricing#gemini-4-hydrogen (2026-11-13)
    // Output includes thinking; implicit cache only, so no cache-write charge.
    (
        "gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
        "1.50",
        "7.50",
        "0.075",
        "0",
    ),
    // Gemini 3.8 系列（2026-09-02 发布，1M 窗口）
    // 介绍价 0.75/3.75/0.075 至 2026-12-31，2027-01-01 起挂牌价 1.50/7.50/0.15；口径同 3.7 Flash，勿加豁免。
    (
        "gemini-3.8-flash",
        "Gemini 3.8 Flash",
        "0.75",
        "3.75",
        "0.075",
        "0",
    ),
    // Gemini 3.7 系列
    // 录的是介绍价（官方公告 + ai.google.dev 价表 + models.dev 三源一致）。
    // ⚠️ 介绍价 2026-12-31 到期，2027-01-01 起恢复挂牌价 1.50/7.50/0.15（3.6/3.8 Flash 同此规则）。
    // 到期后需走 seed + repair 双写改回；届时 models.dev 会先更新，
    // /jason-update-model 审计的 A 段会自动报出这一行作为提醒——
    // 因此这一行刻意不进 audit-ignore.json，勿加豁免（会屏蔽掉该提醒）。
    (
        "gemini-3.7-flash",
        "Gemini 3.7 Flash",
        "0.75",
        "3.75",
        "0.075",
        "0",
    ),
    // Gemini 3.6 系列
    // 2026-09-06 审计：Google 价页已把 3.6 Flash 也改成介绍价 0.75/3.75/0.075（至 2026-12-31），
    // 2027-01-01 起恢复挂牌价 1.50/7.50/0.15。与 3.7/3.8 Flash 同口径，刻意不进 audit-ignore.json。
    (
        "gemini-3.6-flash",
        "Gemini 3.6 Flash",
        "0.75",
        "3.75",
        "0.075",
        "0",
    ),
    // Gemini 3.5 系列
    (
        "gemini-3.5-flash",
        "Gemini 3.5 Flash",
        "1.50",
        "9.00",
        "0.15",
        "0",
    ),
    (
        "gemini-3.5-flash-lite",
        "Gemini 3.5 Flash Lite",
        "0.30",
        "2.50",
        "0.03",
        "0",
    ),
    // Gemini 3.1 系列
    (
        "gemini-3.1-pro-preview",
        "Gemini 3.1 Pro Preview",
        "2",
        "12",
        "0.20",
        "0",
    ),
    (
        "gemini-3.1-flash-lite",
        "Gemini 3.1 Flash Lite",
        "0.25",
        "1.50",
        "0.025",
        "0",
    ),
    (
        "gemini-3.1-flash-lite-preview",
        "Gemini 3.1 Flash Lite Preview",
        "0.25",
        "1.50",
        "0.025",
        "0",
    ),
    // Gemini 3 系列
    (
        "gemini-3-pro-preview",
        "Gemini 3 Pro Preview",
        "2",
        "12",
        "0.2",
        "0",
    ),
    (
        "gemini-3-flash-preview",
        "Gemini 3 Flash Preview",
        "0.5",
        "3",
        "0.05",
        "0",
    ),
    // Gemini 2.5 系列
    (
        "gemini-2.5-pro",
        "Gemini 2.5 Pro",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gemini-2.5-flash",
        "Gemini 2.5 Flash",
        "0.3",
        "2.5",
        "0.03",
        "0",
    ),
    (
        "gemini-2.5-flash-lite",
        "Gemini 2.5 Flash Lite",
        "0.10",
        "0.40",
        "0.01",
        "0",
    ),
    // Gemini 2.0 系列
    (
        "gemini-2.0-flash",
        "Gemini 2.0 Flash",
        "0.10",
        "0.40",
        "0.025",
        "0",
    ),
];
