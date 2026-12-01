//! 借用式内容反序列化、JSON Pointer 和图片引用。

use std::borrow::Cow;
use std::fmt;

use serde::de::{self, Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::Deserialize;

use super::super::{blocks, utils::JsonlSpan};
use crate::session_manager::model::{ImageRef, ImageSource};

// ─── 行位置与 ContentRef ─────────────────────────────────────────────────

/// RFC 6901：`~` → `~0`，`/` → `~1`
pub(crate) fn escape_pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

// ─── 借用式反序列化 ───────────────────────────────────────────────────────

/// 字符串字段：没有转义时借用行缓冲，有转义时才分配。
///
/// serde 只对字段类型恰好是 `Cow<str>` 的情况做借用特判，`Option<Cow<str>>`
/// 会退化成总是拷贝；包一层自定义 visitor 才能让 `Option<Str>` 也借用。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Str<'a>(pub Cow<'a, str>);

impl Str<'_> {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Str<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StrVisitor;
        impl<'de> Visitor<'de> for StrVisitor {
            type Value = Str<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string")
            }
            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(Str(Cow::Borrowed(v)))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(Str(Cow::Owned(v.to_owned())))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(Str(Cow::Owned(v)))
            }
        }
        deserializer.deserialize_str(StrVisitor)
    }
}

pub(crate) fn opt_str<'s>(value: &'s Option<Str<'_>>) -> Option<&'s str> {
    value.as_ref().map(Str::as_str)
}

/// 内容数组里的一项：`input_text` / `output_text` / `input_image` / MCP `image` …
#[derive(Debug, Deserialize)]
pub(crate) struct ContentItem<'a> {
    #[serde(rename = "type", default, borrow)]
    pub ty: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub text: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub image_url: Option<Str<'a>>,
    /// MCP 结果里的 base64 图片
    #[serde(default, borrow)]
    pub data: Option<Str<'a>>,
    #[serde(rename = "mimeType", default, borrow)]
    pub mime_type: Option<Str<'a>>,
}

impl ContentItem<'_> {
    pub fn kind(&self) -> &str {
        opt_str(&self.ty).unwrap_or_default()
    }
}

/// `content` / `output` 字段：字符串，或内容项数组。
#[derive(Debug)]
pub(crate) enum Contents<'a> {
    Text(Str<'a>),
    Items(Vec<ContentItem<'a>>),
}

impl<'de: 'a, 'a> Deserialize<'de> for Contents<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ContentsVisitor;
        impl<'de> Visitor<'de> for ContentsVisitor {
            type Value = Contents<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or an array of content items")
            }
            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(Contents::Text(Str(Cow::Borrowed(v))))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(Contents::Text(Str(Cow::Owned(v.to_owned()))))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(Contents::Text(Str(Cow::Owned(v))))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Contents::Items(Vec::new()))
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Contents::Items(Vec::new()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element::<ContentItem<'de>>()? {
                    items.push(item);
                }
                Ok(Contents::Items(items))
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                // 未知形状：整体跳过
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Contents::Items(Vec::new()))
            }
        }
        deserializer.deserialize_any(ContentsVisitor)
    }
}

impl Contents<'_> {
    /// 所有文本项（`input_text` / `output_text` / `text` / `summary_text` …）的
    /// `(下标, 文本)`；字符串形式时下标为 `None`。
    pub fn texts(&self) -> Vec<(Option<usize>, &str)> {
        match self {
            Contents::Text(text) => vec![(None, text.as_str())],
            Contents::Items(items) => items
                .iter()
                .enumerate()
                .filter(|(_, item)| !matches!(item.kind(), "input_image" | "image"))
                .filter_map(|(i, item)| opt_str(&item.text).map(|t| (Some(i), t)))
                .collect(),
        }
    }

    /// 文本项以 `sep` 拼接（跳过空白项）
    pub fn joined_text(&self, sep: &str) -> String {
        self.texts()
            .into_iter()
            .map(|(_, t)| t)
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join(sep)
    }

    /// 文本全文的 JSON Pointer：只有一项时指向该项，否则指向整个字段
    /// （P2 取全文时需把内容项数组的 `text` 拼起来）。
    pub fn text_pointer(&self, field: &str) -> String {
        let texts = self.texts();
        match texts.as_slice() {
            [(Some(i), _)] => format!("{field}/{i}/text"),
            _ => field.to_string(),
        }
    }
}

/// 去掉 `file://` 前缀
pub(crate) fn strip_file_url(path: &str) -> &str {
    path.strip_prefix("file://").unwrap_or(path)
}

// ─── 图片 ────────────────────────────────────────────────────────────────

/// `data:image/png;base64,…` → 内联图片引用；不是 data URL 时：本地路径 → LocalFile，其余忽略。
pub(crate) fn image_from_url(url: &str, span: JsonlSpan, pointer: String) -> Option<ImageRef> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',')?;
        let media_type = meta.split(';').next().filter(|m| !m.is_empty());
        return Some(ImageRef {
            source: ImageSource::Inline {
                content: span.content_ref(pointer),
            },
            media_type: media_type.unwrap_or("image/png").to_string(),
            size: blocks::estimate_base64_size(data.len()),
            alt: None,
        });
    }
    if url.starts_with("file://") || url.starts_with('/') {
        return Some(local_image(strip_file_url(url)));
    }
    None
}

/// 本地图片文件引用；大小取自文件元数据（文件已不存在时为 0）
pub(crate) fn local_image(path: &str) -> ImageRef {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let media_type = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => "image/png",
    };
    let size = std::fs::metadata(path)
        .map(|m| u32::try_from(m.len()).unwrap_or(u32::MAX))
        .unwrap_or(0);
    ImageRef {
        source: ImageSource::LocalFile {
            path: path.to_string(),
        },
        media_type: media_type.to_string(),
        size,
        alt: None,
    }
}
