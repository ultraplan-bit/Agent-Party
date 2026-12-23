//! 内置模型定价数据；金额单位为 USD / 百万 tokens。

use super::PricingRow;

pub(super) const PRICING: &[PricingRow] = &[
    // Claude Fable 5.2（2026-11-11 核对官方标准价；缓存写入为 5 分钟 TTL）
    // 来源：https://www.anthropic.com/pricing#api；fast mode 为 2x 标准价，不入表。
    (
        "claude-fable-5-2",
        "Claude Fable 5.2",
        "8",
        "40",
        "0.20",
        "10",
    ),
    (
        "claude-mythos-5-2",
        "Claude Mythos 5.2",
        "8",
        "40",
        "0.20",
        "10",
    ),
    // Claude Fable 5.1 / Mythos 5.1（2026-09-01 发布；同 Fable 5 价，
    // 但缓存读为 0.025x = $0.25，非 Fable 5 的 $1）
    (
        "claude-fable-5-1",
        "Claude Fable 5.1",
        "10",
        "50",
        "0.25",
        "12.50",
    ),
    (
        "claude-mythos-5-1",
        "Claude Mythos 5.1",
        "10",
        "50",
        "0.25",
        "12.50",
    ),
    // Claude Fable 5（Opus 之上的新档）
    (
        "claude-fable-5",
        "Claude Fable 5",
        "10",
        "50",
        "1.00",
        "12.50",
    ),
    (
        "claude-mythos-5",
        "Claude Mythos 5",
        "10",
        "50",
        "1.00",
        "12.50",
    ),
    // Claude Opus 5.6（2026-12-21 发布；与 Opus 5.5 同价，缓存读同为 0.05x）
    ("claude-opus-5-6", "Claude Opus 5.6", "4", "20", "0.20", "5"),
    // Claude Opus 5.5（2026-09-23 发布；缓存读为 0.05x = $0.20，非常规 0.1x 的
    // $0.40，也非 Opus 5 的 $0.50；fast mode $8/$40 不入表）
    ("claude-opus-5-5", "Claude Opus 5.5", "4", "20", "0.20", "5"),
    // Claude Opus 5（与 Opus 4.8 同价位；fast mode $10/$50 不入表）
    ("claude-opus-5", "Claude Opus 5", "5", "25", "0.50", "6.25"),
    // Claude 4.8 系列
    (
        "claude-opus-4-8",
        "Claude Opus 4.8",
        "5",
        "25",
        "0.50",
        "6.25",
    ),
    // Claude Sonnet 5.6（2026-12-21 发布；与 Sonnet 5.5 同价，缓存读同为 0.05x）
    (
        "claude-sonnet-5-6",
        "Claude Sonnet 5.6",
        "2",
        "10",
        "0.10",
        "2.50",
    ),
    // Claude Sonnet 5.5（2026-09-28 发布；同 Sonnet 5 价，但缓存读为
    // 0.05x = $0.10，非 Sonnet 5 的 $0.20）
    (
        "claude-sonnet-5-5",
        "Claude Sonnet 5.5",
        "2",
        "10",
        "0.10",
        "2.50",
    ),
    // Claude Haiku 5.5（2026-10-07 发布；按提示词长度分档，表内只存
    // 10 万 token 以内的标准档，超过时 $0.50/$2.50 的高档不入表）
    (
        "claude-haiku-5-5",
        "Claude Haiku 5.5",
        "0.10",
        "0.50",
        "0.01",
        "0.125",
    ),
    // Claude Sonnet 5（官方定价页 2026-09 确认：$2/$10 介绍价转为正式价，
    // 原定 09-01 涨至 $3/$15 取消）
    (
        "claude-sonnet-5",
        "Claude Sonnet 5",
        "2",
        "10",
        "0.20",
        "2.50",
    ),
    // Claude 4.7 系列
    (
        "claude-opus-4-7",
        "Claude Opus 4.7",
        "5",
        "25",
        "0.50",
        "6.25",
    ),
    // Claude 4.6 系列（裸 id 行覆盖无日期后缀的日志变体，与 dated 行同价）
    (
        "claude-opus-4-6",
        "Claude Opus 4.6",
        "5",
        "25",
        "0.50",
        "6.25",
    ),
    (
        "claude-sonnet-4-6",
        "Claude Sonnet 4.6",
        "3",
        "15",
        "0.30",
        "3.75",
    ),
    (
        "claude-opus-4-6-20260206",
        "Claude Opus 4.6",
        "5",
        "25",
        "0.50",
        "6.25",
    ),
    (
        "claude-sonnet-4-6-20260217",
        "Claude Sonnet 4.6",
        "3",
        "15",
        "0.30",
        "3.75",
    ),
    // Claude 4.5 系列
    (
        "claude-opus-4-5-20251101",
        "Claude Opus 4.5",
        "5",
        "25",
        "0.50",
        "6.25",
    ),
    (
        "claude-sonnet-4-5-20250929",
        "Claude Sonnet 4.5",
        "3",
        "15",
        "0.30",
        "3.75",
    ),
    (
        "claude-haiku-4-5-20251001",
        "Claude Haiku 4.5",
        "1",
        "5",
        "0.10",
        "1.25",
    ),
    // Claude 4 系列 (Legacy Models)
    (
        "claude-opus-4-20250514",
        "Claude Opus 4",
        "15",
        "75",
        "1.50",
        "18.75",
    ),
    (
        "claude-opus-4-1-20250805",
        "Claude Opus 4.1",
        "15",
        "75",
        "1.50",
        "18.75",
    ),
    (
        "claude-sonnet-4-20250514",
        "Claude Sonnet 4",
        "3",
        "15",
        "0.30",
        "3.75",
    ),
    // Claude 3.5 系列
    (
        "claude-3-5-haiku-20241022",
        "Claude 3.5 Haiku",
        "0.80",
        "4",
        "0.08",
        "1",
    ),
    (
        "claude-3-5-sonnet-20241022",
        "Claude 3.5 Sonnet",
        "3",
        "15",
        "0.30",
        "3.75",
    ),
];
