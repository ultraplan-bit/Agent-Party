//! 内置模型定价数据；金额单位为 USD / 百万 tokens。

use super::PricingRow;

pub(super) const PRICING: &[PricingRow] = &[
    // GPT-6 系列（Astra 2026-09-04 发布，1.05M 窗口；Sol / Luna 2026-09-22 发布）
    // 2026-09-23 核对官方价页 + 模型页 + models.dev：录入 Standard 短上下文价，
    // cache read 0.1×、cache write 1.25× 输入价。>272K 长上下文档（输入与缓存 2×、输出 1.5×）、
    // Batch/Flex、Fast mode、区域加价本表无法表达，与 gpt-5.5 同样忽略。
    // effort 档 low/medium/high/xhigh 由查价剥后缀回落到本行；max 不在剥离列表
    //（会与 *-max 真 id 撞名），不另加后缀行。
    ("gpt-6-astra", "GPT-6 Astra", "10", "50", "1", "12.5"),
    // GPT-6.2 Sol / Astra（2026-11-17 发布）：2026-11-17 核对官方模型页 + 价页 + models.dev，
    // 取 Standard ≤272K 短上下文价，cache write 取 30 分钟档（12 小时档为 2 倍）。
    // 长上下文档、Batch/Fast/Ultrafast 与 astra-law 配置本表无法表达，同 GPT-6 一样忽略。
    // https://developers.openai.com/api/docs/models/gpt-6.2-sol
    // https://developers.openai.com/api/docs/models/gpt-6.2-astra
    ("gpt-6.2-sol", "GPT-6.2 Sol", "2", "10", "0.10", "2.50"),
    ("gpt-6.2-astra", "GPT-6.2 Astra", "8", "40", "0.40", "10"),
    // GPT-6.1 Sol: Standard short-context pricing; cached input is 0.05× input.
    // https://developers.openai.com/api/docs/models/gpt-6.1-sol
    ("gpt-6.1-sol", "GPT-6.1 Sol", "2", "10", "0.10", "2.50"),
    // GPT-6.1 Terra（2026-10-26 发布）：2026-11-02 核对官方模型页 + 价页，取 Standard 短上下文价，
    // cache write 取 30 分钟档（12 小时档为 2 倍）。
    // https://developers.openai.com/api/docs/models/gpt-6.1-terra
    ("gpt-6.1-terra", "GPT-6.1 Terra", "1", "5", "0.05", "1.25"),
    ("gpt-6-sol", "GPT-6 Sol", "2", "10", "0.20", "2.50"),
    ("gpt-6-luna", "GPT-6 Luna", "0.10", "0.50", "0.01", "0.125"),
    // GPT-5.6 系列（Sol / Terra / Luna，2026-06 发布）
    // 5.6 家族起 cache write 收 1.25× 输入价（此前 GPT 模型写缓存免费，勿回填旧系列）
    // 2026-09-06 审计：Sol 改促销价 4/20/0.40/5（OpenAI 价页原文"至少持续到 2026-11-21"），
    // 挂牌价 5/30/0.50/6.25。录促销价、不进豁免表：促销结束 models.dev 更新后审计会自动报出。
    ("gpt-5.6-sol", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    // 2026-07-30 OpenAI 降价：luna -80%、terra -20%，sol 不变（Fast mode 2× 价不入表）
    ("gpt-5.6-terra", "GPT-5.6 Terra", "2", "12", "0.20", "2.50"),
    (
        "gpt-5.6-luna",
        "GPT-5.6 Luna",
        "0.20",
        "1.20",
        "0.02",
        "0.25",
    ),
    // GPT-5.6 Cyber（Daybreak 计划的网安模型，需 Trusted Access；2026-09-23 核对官方价页）。
    // 别名 gpt-daybreak-red-latest / gpt-daybreak-blue-latest 当前分别指向 gpt-5.6-cyber /
    // gpt-5.6-sol，官方明说别名改指向时价格随之改变，故别名不入表。
    (
        "gpt-5.6-cyber",
        "GPT-5.6 Cyber",
        "12.50",
        "75",
        "1.25",
        "15.625",
    ),
    // 裸名 gpt-5.6 是 sol 的官方别名；effort 后缀对齐 gpt-5.5 系列的记账形态。
    // 查价先精确匹配 id 再剥 effort 后缀，这些行必须与 sol 同步改价，否则旧价会压过基础行。
    ("gpt-5.6", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    ("gpt-5.6-low", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    ("gpt-5.6-medium", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    ("gpt-5.6-high", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    ("gpt-5.6-xhigh", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    ("gpt-5.6-minimal", "GPT-5.6 Sol", "4", "20", "0.40", "5"),
    // GPT-5.5 系列
    ("gpt-5.5", "GPT-5.5", "5", "30", "0.50", "0"),
    ("gpt-5.5-low", "GPT-5.5", "5", "30", "0.50", "0"),
    ("gpt-5.5-medium", "GPT-5.5", "5", "30", "0.50", "0"),
    ("gpt-5.5-high", "GPT-5.5", "5", "30", "0.50", "0"),
    ("gpt-5.5-xhigh", "GPT-5.5", "5", "30", "0.50", "0"),
    ("gpt-5.5-minimal", "GPT-5.5", "5", "30", "0.50", "0"),
    // GPT-5.4 系列
    ("gpt-5.4", "GPT-5.4", "2.50", "15", "0.25", "0"),
    ("gpt-5.4-mini", "GPT-5.4 Mini", "0.75", "4.50", "0.075", "0"),
    ("gpt-5.4-nano", "GPT-5.4 Nano", "0.20", "1.25", "0.02", "0"),
    // GPT-5.2 系列
    ("gpt-5.2", "GPT-5.2", "1.75", "14", "0.175", "0"),
    ("gpt-5.2-low", "GPT-5.2", "1.75", "14", "0.175", "0"),
    ("gpt-5.2-medium", "GPT-5.2", "1.75", "14", "0.175", "0"),
    ("gpt-5.2-high", "GPT-5.2", "1.75", "14", "0.175", "0"),
    ("gpt-5.2-xhigh", "GPT-5.2", "1.75", "14", "0.175", "0"),
    ("gpt-5.2-codex", "GPT-5.2 Codex", "1.75", "14", "0.175", "0"),
    (
        "gpt-5.2-codex-low",
        "GPT-5.2 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.2-codex-medium",
        "GPT-5.2 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.2-codex-high",
        "GPT-5.2 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.2-codex-xhigh",
        "GPT-5.2 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    // GPT-5.3 Codex 系列
    ("gpt-5.3-codex", "GPT-5.3 Codex", "1.75", "14", "0.175", "0"),
    (
        "gpt-5.3-codex-spark",
        "GPT-5.3 Codex Spark",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.3-codex-low",
        "GPT-5.3 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.3-codex-medium",
        "GPT-5.3 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.3-codex-high",
        "GPT-5.3 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    (
        "gpt-5.3-codex-xhigh",
        "GPT-5.3 Codex",
        "1.75",
        "14",
        "0.175",
        "0",
    ),
    // GPT-5.1 系列
    ("gpt-5.1", "GPT-5.1", "1.25", "10", "0.125", "0"),
    ("gpt-5.1-low", "GPT-5.1", "1.25", "10", "0.125", "0"),
    ("gpt-5.1-medium", "GPT-5.1", "1.25", "10", "0.125", "0"),
    ("gpt-5.1-high", "GPT-5.1", "1.25", "10", "0.125", "0"),
    ("gpt-5.1-minimal", "GPT-5.1", "1.25", "10", "0.125", "0"),
    ("gpt-5.1-codex", "GPT-5.1 Codex", "1.25", "10", "0.125", "0"),
    (
        "gpt-5.1-codex-mini",
        "GPT-5.1 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5.1-codex-max",
        "GPT-5.1 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5.1-codex-max-high",
        "GPT-5.1 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5.1-codex-max-xhigh",
        "GPT-5.1 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    // GPT-5 系列
    ("gpt-5", "GPT-5", "1.25", "10", "0.125", "0"),
    ("gpt-5-low", "GPT-5", "1.25", "10", "0.125", "0"),
    ("gpt-5-medium", "GPT-5", "1.25", "10", "0.125", "0"),
    ("gpt-5-high", "GPT-5", "1.25", "10", "0.125", "0"),
    ("gpt-5-minimal", "GPT-5", "1.25", "10", "0.125", "0"),
    ("gpt-5-codex", "GPT-5 Codex", "1.25", "10", "0.125", "0"),
    ("gpt-5-codex-low", "GPT-5 Codex", "1.25", "10", "0.125", "0"),
    (
        "gpt-5-codex-medium",
        "GPT-5 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5-codex-high",
        "GPT-5 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5-codex-mini",
        "GPT-5 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5-codex-mini-medium",
        "GPT-5 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    (
        "gpt-5-codex-mini-high",
        "GPT-5 Codex",
        "1.25",
        "10",
        "0.125",
        "0",
    ),
    // OpenAI Reasoning 系列
    ("o3", "OpenAI o3", "2", "8", "0.50", "0"),
    ("o4-mini", "OpenAI o4-mini", "1.10", "4.40", "0.275", "0"),
    // GPT-4.1 系列
    ("gpt-4.1", "GPT-4.1", "2", "8", "0.50", "0"),
    ("gpt-4.1-mini", "GPT-4.1 Mini", "0.40", "1.60", "0.10", "0"),
    ("gpt-4.1-nano", "GPT-4.1 Nano", "0.10", "0.40", "0.025", "0"),
    // OpenAI 文本模型补全（2026-09-23）：各模型页的标准 token 价。
    // 来源：https://developers.openai.com/api/docs/models/<model_id>
    // 已按 /api/docs/deprecations 排除弃用模型；不含工具调用费及多模态价格。
    // Pro 系列未提供缓存折扣，与 o3-pro 一样将未支持的缓存价格记为 0。
    // 有意不收：chat-latest 是滚动别名（改指向即改价）；gpt-rosalind-research 官方
    // 2026-10-05 才开始计费且仅限 Trusted Access，提前入表会给免费期用量记账。
    ("gpt-5.5-pro", "GPT-5.5 Pro", "30", "180", "0", "0"),
    ("gpt-5.4-pro", "GPT-5.4 Pro", "30", "180", "0", "0"),
    ("gpt-5.2-pro", "GPT-5.2 Pro", "21", "168", "0", "0"),
    ("gpt-4o", "GPT-4o", "2.50", "10", "1.25", "0"),
    ("gpt-4o-mini", "GPT-4o Mini", "0.15", "0.60", "0.075", "0"),
];
