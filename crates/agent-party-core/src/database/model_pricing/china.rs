//! 内置模型定价数据；金额单位为 USD / 百万 tokens。

use super::PricingRow;

pub(super) const PRICING: &[PricingRow] = &[
    // StepFun 系列：CNY 按 1 USD ≈ 7.14 CNY 折算，保留两位小数。
    // Step 5 Preview 官方输入 / 输出 / 缓存读取：7 / 20 / 0.70 元（缓存读取 2026-10-14
    // 起由 0.35 元上调；此前已按量调用过的老用户仍按 0.35 元计，表里取现行挂牌价）。
    (
        "step-5-preview",
        "Step 5 Preview",
        "0.98",
        "2.80",
        "0.10",
        "0",
    ),
    (
        "step-3.7-flash",
        "Step 3.7 Flash",
        "0.19",
        "1.13",
        "0.04",
        "0",
    ),
    (
        "step-3.5-flash",
        "Step 3.5 Flash",
        "0.10",
        "0.30",
        "0.02",
        "0",
    ),
    (
        "step-3.5-flash-2603",
        "Step 3.5 Flash 2603",
        "0.10",
        "0.30",
        "0.02",
        "0",
    ),
    // ====== 国产模型 (USD/1M tokens) ======
    // Doubao (字节跳动)
    // Seed 2.1 系列（2026-06 火山引擎官方 list 价，CNY 按 ~7.14 折算）：
    //   pro   输入 6 元 / 输出 30 元 / 命中 1.2 元
    //   turbo 输入 3 元 / 输出 15 元 / 命中 0.6 元
    // 「缓存存储 0.017 元/M/小时」是按时长计费的存储费，与本表 cache_creation（按 token 写入价）口径不同，置 0。
    (
        "doubao-seed-2-1-pro",
        "Doubao Seed 2.1 Pro",
        "0.84",
        "4.2",
        "0.17",
        "0",
    ),
    (
        "doubao-seed-2-1-turbo",
        "Doubao Seed 2.1 Turbo",
        "0.42",
        "2.1",
        "0.08",
        "0",
    ),
    (
        "doubao-seed-code",
        "Doubao Seed Code",
        "0.17",
        "1.11",
        "0.02",
        "0",
    ),
    (
        "doubao-seed-2-0-pro",
        "Doubao Seed 2.0 Pro",
        "0.47",
        "2.37",
        "0.09",
        "0",
    ),
    (
        "doubao-seed-2-0-code",
        "Doubao Seed 2.0 Code",
        "0.47",
        "2.37",
        "0.09",
        "0",
    ),
    (
        "doubao-seed-2-0-code-preview-latest",
        "Doubao Seed 2.0 Code Preview",
        "0.47",
        "2.37",
        "0.09",
        "0",
    ),
    (
        "doubao-seed-2-0-lite",
        "Doubao Seed 2.0 Lite",
        "0.08",
        "0.50",
        "0.017",
        "0",
    ),
    (
        "doubao-seed-2-0-mini",
        "Doubao Seed 2.0 Mini",
        "0.03",
        "0.31",
        "0.0056",
        "0",
    ),
    // DeepSeek 系列
    (
        "deepseek-v3.2",
        "DeepSeek V3.2",
        "0.28",
        "0.42",
        "0.028",
        "0",
    ),
    (
        "deepseek-v3.1",
        "DeepSeek V3.1",
        "0.55",
        "1.67",
        "0.055",
        "0",
    ),
    ("deepseek-v3", "DeepSeek V3", "0.28", "1.11", "0.028", "0"),
    // ── DeepSeek V4 系列：2026-08-16 16:00 UTC 起改为峰谷双档计价 ──
    // 官方价页（api-docs.deepseek.com/quick_start/pricing，中英一致）直接挂 USD，
    // 不再需要 CNY 折算。高峰时段 = 北京时间 9:00-12:00 与 14:00-18:00
    // （= UTC 01:00-04:00、06:00-10:00），共 7h/天；其余 17h 为空闲档。
    //
    // 🔴 本表每模型仅一行、无时段维度，**统一录高峰档**（Jason 2026-08-18 拍板）：
    //   ① 官方措辞是「空闲价为高峰价的一半」，高峰档才是基准挂牌价；
    //   ② 高峰时段正是中文用户的工作时间，是 AI 编程主力时段。
    //   代价=夜间/凌晨用量高估一倍。勿按「阶梯取低档」惯例改成空闲档。
    //
    // input=缓存未命中价，cache_read=缓存命中价；DeepSeek 不单收 cache write → 0。
    //
    // ── 2026-09-11：V4 Flash 退役，三个 id 全部由 DeepSeek-V4.1-Flash 承接 ──
    // 官方价页原文：legacy names `deepseek-v4-flash` / `deepseek-v4-flash-vision-exp`
    // 仍被接受，但「the corresponding models have been retired」，请求由 V4.1-Flash 服务
    // 并按 Flash 价计费 → 三者同价。V4.1 Flash 高峰档 0.3/1.2/0.006（空闲档 0.15/0.6/0.003
    // 恰为一半；models.dev 录的正是空闲档，故审计 A 段会长期报这几行，属预期）。
    // deepseek-flash 是官方当前唯一推荐名，必须单列：查价前缀兜底是 LIKE '{id}-%'，
    // 只命中更长的行，短 id 匹配不到 deepseek-v4-flash，缺行即静默按 0 计费。
    //
    // 🔴 deepseek-chat / deepseek-reasoner 停在 V4 Flash 高峰档不动（2026-09-11 复核）：
    // 官方文档站已全站搜不到这两个 id、models.dev 第一方条目也已删除 —— 无权威源可证
    // 「跟随 V4.1 Flash 降价」或「已下线」任一方向，按无源不动原则保留旧值。
    (
        "deepseek-chat",
        "DeepSeek Chat",
        "0.44",
        "1.32",
        "0.014",
        "0",
    ),
    (
        "deepseek-reasoner",
        "DeepSeek Reasoner",
        "0.44",
        "1.32",
        "0.014",
        "0",
    ),
    (
        "deepseek-flash",
        "DeepSeek V4.1 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    // 第三方上游（OpenCode Go、OpenRouter 的 deepseek/ 命名空间、Hermes 预设等）用带版本号的
    // deepseek-v4.1-flash。点号版本既剥不成 deepseek-flash，前缀兜底也只命中更长的行，
    // 不单列会显示「未定价」并按 0 计费
    (
        "deepseek-v4.1-flash",
        "DeepSeek V4.1 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    (
        "deepseek-v4.1-flash-1017",
        "DeepSeek V4.1 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    (
        "deepseek-v4.1-flash-1214",
        "DeepSeek V4.1 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    (
        "deepseek-v4-flash",
        "DeepSeek V4 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    // 部分上游（如阿里百炼）回传 4 位 MMDD 日期变体。查价的
    // strip_model_date_suffix 只剥 ISO / 8 位 YYYYMMDD / 6 位 YYMMDD，
    // 剥不到裸 id，前缀兜底也只匹配更长的行 —— 不补别名会静默按 0 计费
    (
        "deepseek-v4-flash-0731",
        "DeepSeek V4 Flash",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    // 旧视觉实验名，官方定价页明示「仍被接受、由 V4.1-Flash 承接并按 Flash 价计费」。
    // 官方安装脚本 ≤1.2.0 写过这个 id，存量供应商仍在用；前缀兜底匹配不到更短的
    // deepseek-v4-flash，不单列会静默按 0 计费
    (
        "deepseek-v4-flash-vision-exp",
        "DeepSeek V4 Flash Vision Exp",
        "0.3",
        "1.2",
        "0.006",
        "0",
    ),
    // V4 Pro 高峰档 1.32/3.96/0.044（CNY 9/27/0.3）。官方 2026-09-12 撤回了「09-14 起
    // 路由到 V4.1 Flash」的公告，定价页注(2)：9 月 14 日之后继续提供 V4 Pro API，
    // 计费方式保持不变（2026-09-15 复核）。
    // 🔴 勿按未生效的厂商公告提前改价：v3.20.3 曾因此发出 0.3/1.2/0.006 错价。
    (
        "deepseek-v4-pro",
        "DeepSeek V4 Pro",
        "1.32",
        "3.96",
        "0.044",
        "0",
    ),
    // Kimi (月之暗面)
    (
        "kimi-k2-thinking",
        "Kimi K2 Thinking",
        "0.55",
        "2.20",
        "0.10",
        "0",
    ),
    ("kimi-k2-0905", "Kimi K2", "0.55", "2.20", "0.10", "0"),
    (
        "kimi-k2-turbo",
        "Kimi K2 Turbo",
        "1.11",
        "8.06",
        "0.14",
        "0",
    ),
    ("kimi-k2.5", "Kimi K2.5", "0.60", "3.00", "0.10", "0"),
    ("kimi-k2.6", "Kimi K2.6", "0.95", "4.00", "0.16", "0"),
    (
        "kimi-k2.7-code",
        "Kimi K2.7 Code",
        "0.95",
        "4.00",
        "0.19",
        "0",
    ),
    // HighSpeed 加速档=本体 2 倍价（Kimi 官方一贯模式，同 K2 Turbo）
    (
        "kimi-k2.7-code-highspeed",
        "Kimi K2.7 Code HighSpeed",
        "1.90",
        "8.00",
        "0.38",
        "0",
    ),
    // 2026-10-19 官方价页：K3 缓存写入按 TTL 计费，默认 5 分钟档 $3（1 小时档 $6，取默认档）
    ("kimi-k3", "Kimi K3", "3.00", "15.00", "0.30", "3.00"),
    // Kimi For Coding 套餐里 K3 的裸名（无 kimi- 前缀），同标准 list 价
    ("k3", "Kimi K3", "3.00", "15.00", "0.30", "3.00"),
    // 2026-10-24 官方价页：K3.1 Pro 缓存写入取默认 5 分钟档（1 小时档为 2 倍）。
    // HighSpeed 只有输入/输出/缓存写翻倍，缓存读仍是 $0.20，别按 K2.7 的 2 倍规律改
    (
        "kimi-k3.1-pro",
        "Kimi K3.1 Pro",
        "2.00",
        "10.00",
        "0.20",
        "2.00",
    ),
    (
        "kimi-k3.1-pro-highspeed",
        "Kimi K3.1 Pro HighSpeed",
        "4.00",
        "20.00",
        "0.20",
        "4.00",
    ),
    // Kimi Code 套餐里的裸名（无 kimi- 前缀），同标准 list 价
    ("k3.1-pro", "Kimi K3.1 Pro", "2.00", "10.00", "0.20", "2.00"),
    (
        "k3.1-pro-highspeed",
        "Kimi K3.1 Pro HighSpeed",
        "4.00",
        "20.00",
        "0.20",
        "4.00",
    ),
    // 腾讯混元 (Tencent Hunyuan)（官方 CNY 1/4/0.25 按 1 USD ≈ 7.14 折算；Hy3 阶梯计价取最低档）
    ("hunyuan-hy3", "Hunyuan Hy3", "0.14", "0.56", "0.035", "0"),
    ("hy3", "Hunyuan Hy3", "0.14", "0.56", "0.035", "0"),
    // Hy4 preview：官方广州地域 CNY 6/18/0.3（1823/130055，2026-09-11 版）按 7.14 折算，无阶梯
    (
        "hy4-preview",
        "Hunyuan Hy4 Preview",
        "0.84",
        "2.52",
        "0.042",
        "0",
    ),
    // MiniMax 系列
    // 2026-09-06 审计：官方按量价页（platform.minimax.io/docs/guides/pricing-paygo）
    // M2 / M2.1 / M2.5 均为 0.3/1.2/0.03/0.375，models.dev 一致；旧值 0.27/0.95 与 0.15 为早期误录。
    (
        "minimax-m2.1",
        "MiniMax M2.1",
        "0.30",
        "1.20",
        "0.03",
        "0.375",
    ),
    (
        "minimax-m2.1-lightning",
        "MiniMax M2.1 Lightning",
        "0.27",
        "2.33",
        "0.03",
        "0",
    ),
    ("minimax-m2", "MiniMax M2", "0.30", "1.20", "0.03", "0.375"),
    (
        "minimax-m2.5",
        "MiniMax M2.5",
        "0.30",
        "1.20",
        "0.03",
        "0.375",
    ),
    (
        "minimax-m2.5-lightning",
        "MiniMax M2.5 Lightning",
        "0.30",
        "2.40",
        "0.03",
        "0",
    ),
    (
        "minimax-m2.7",
        "MiniMax M2.7",
        "0.30",
        "1.20",
        "0.06",
        "0.375",
    ),
    (
        "minimax-m2.7-highspeed",
        "MiniMax M2.7 Highspeed",
        "0.60",
        "2.40",
        "0.06",
        "0.375",
    ),
    ("minimax-m3", "MiniMax M3", "0.30", "1.20", "0.06", "0"),
    (
        "minimax-m3.1-flash",
        "MiniMax M3.1 Flash",
        "0.15",
        "0.60",
        "0.015",
        "0",
    ),
    ("minimax-m4", "MiniMax M4", "0.80", "3.10", "0.05", "0"),
    // GLM (智谱)
    ("glm-4.7", "GLM-4.7", "0.6", "2.2", "0.11", "0"),
    ("glm-4.6", "GLM-4.6", "0.6", "2.2", "0.11", "0"),
    ("glm-5", "GLM-5", "1", "3.2", "0.2", "0"),
    ("glm-5.1", "GLM-5.1", "1.4", "4.4", "0.26", "0"),
    ("glm-5.2", "GLM-5.2", "1.4", "4.4", "0.26", "0"),
    ("glm-5.3", "GLM-5.3", "1.4", "4.4", "0.26", "0"),
    ("glm-5.4", "GLM-5.4", "1.4", "4.4", "0.26", "0"),
    (
        "glm-5.3-flash",
        "GLM-5.3-Flash",
        "0.15",
        "0.50",
        "0.03",
        "0",
    ),
    (
        "glm-5.3-flashx",
        "GLM-5.3-FlashX",
        "0.37",
        "1.25",
        "0.075",
        "0",
    ),
    ("glm-5-turbo", "GLM-5-Turbo", "1.2", "4", "0.24", "0"),
    ("glm-5v-turbo", "GLM-5V-Turbo", "1.2", "4", "0.24", "0"),
    // LongCat (美团)
    ("longcat-2.5", "LongCat-2.5", "0.30", "1.20", "0.006", "0"),
    ("longcat-2.0", "LongCat-2.0", "0.30", "1.20", "0.006", "0"),
    // MiMo (小米)
    (
        "mimo-v2-flash",
        "MiMo V2 Flash",
        "0.09",
        "0.29",
        "0.009",
        "0",
    ),
    ("mimo-v2-pro", "MiMo V2 Pro", "0.435", "0.87", "0.0036", "0"),
    ("mimo-v2.5", "MiMo V2.5", "0.14", "0.28", "0.0028", "0"),
    (
        "mimo-v2.5-pro",
        "MiMo V2.5 Pro",
        "0.435",
        "0.87",
        "0.0036",
        "0",
    ),
    // Qwen 系列 (阿里巴巴)
    // 2026-11-16：https://www.qwencloud.com/models/qwen4-max（新加坡，USD/百万 token）；
    // 无阶梯，思考/非思考同价；缓存写入取默认 5 分钟档（1 小时档 $3）。
    ("qwen4-max", "Qwen4 Max", "1.50", "4.50", "0.075", "1.875"),
    (
        "qwen4-35b-a3b",
        "Qwen4 35B A3B",
        "0.06",
        "0.36",
        "0.003",
        "0.075",
    ),
    ("qwen3.8-max", "Qwen3.8 Max", "2", "6", "0.25", "2.50"),
    // 2026-09-06：阿里国际站价页 0.15/0.47 全区间（0<Token≤1M）平价、无阶梯；
    // 缓存两列官方只注明"非常规比例"未给数字，取 models.dev（与 qwen3.8-max 同口径）
    (
        "qwen3.8-flash",
        "Qwen3.8 Flash",
        "0.15",
        "0.47",
        "0.016",
        "0.20",
    ),
    // 2026-09-15：开放权重两款，取阿里国际站（新加坡）模型页单价，无阶梯；缓存两列为
    // 隐式缓存命中价与显式缓存创建价，与 qwen3.8-max 同口径
    (
        "qwen3.8-2.4t-a95b",
        "Qwen3.8 2.4T A95B",
        "2",
        "6",
        "0.25",
        "2.50",
    ),
    ("qwen3.8-27b", "Qwen3.8 27B", "0.50", "3", "0.10", "0.625"),
    ("qwen3.7-max", "Qwen3.7 Max", "2.50", "7.50", "0.25", "0"),
    ("qwen3.7-plus", "Qwen3.7 Plus", "0.40", "1.60", "0.08", "0"),
    // 2026-10-19：阿里国际站（新加坡）价页。qwen3.7-flash 阶梯计价取最低档（≤32K），
    // 缓存两列按 qwen3.8 同口径（隐式命中 20%、显式创建 125%）；qwen3.6-27b 无阶梯、
    // 价页未列缓存价；qwen3.8-omni-flash 取文本价，价页只列缓存命中价
    (
        "qwen3.7-flash",
        "Qwen3.7 Flash",
        "0.03",
        "0.13",
        "0.006",
        "0.0375",
    ),
    ("qwen3.6-27b", "Qwen3.6 27B", "0.60", "3.60", "0", "0"),
    (
        "qwen3.8-omni-flash",
        "Qwen3.8 Omni Flash",
        "0.15",
        "0.47",
        "0.016",
        "0",
    ),
    (
        "qwen3.6-plus",
        "Qwen3.6 Plus",
        "0.325",
        "1.95",
        "0.065",
        "0",
    ),
    (
        "qwen3.6-flash",
        "Qwen3.6 Flash",
        "0.1875",
        "1.125",
        "0.0375",
        "0",
    ),
    ("qwen3.5-plus", "Qwen3.5 Plus", "0.26", "1.56", "0.052", "0"),
    ("qwen3-max", "Qwen3 Max", "0.78", "3.90", "0", "0"),
    (
        "qwen3-235b-a22b",
        "Qwen3 235B-A22B",
        "0.70",
        "8.40",
        "0",
        "0",
    ),
    (
        "qwen3-coder-plus",
        "Qwen3 Coder Plus",
        "0.65",
        "3.25",
        "0.13",
        "0",
    ),
    (
        "qwen3-coder-480b",
        "Qwen3 Coder 480B",
        "0.65",
        "3.25",
        "0",
        "0",
    ),
    (
        "qwen3-coder-480b-a35b-instruct",
        "Qwen3 Coder 480B-A35B Instruct",
        "0.65",
        "3.25",
        "0",
        "0",
    ),
    (
        "qwen3-coder-flash",
        "Qwen3 Coder Flash",
        "0.195",
        "0.975",
        "0.039",
        "0",
    ),
    (
        "qwen3-coder-next",
        "Qwen3 Coder Next",
        "0.12",
        "0.75",
        "0",
        "0",
    ),
    ("qwq-plus", "QwQ Plus", "0.80", "2.40", "0", "0"),
    ("qwq-32b", "QwQ 32B", "0.20", "0.60", "0", "0"),
    ("qwen3-32b", "Qwen3 32B", "0.16", "0.64", "0", "0"),
];
