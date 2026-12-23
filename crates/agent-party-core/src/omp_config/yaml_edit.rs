//! 保留其他字节的YAML供应商节点编辑。

use super::validate_provider;
use super::validation::invalid_provider;
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::Value;

pub(super) fn parse(text: &str) -> Result<serde_yaml::Value, AppError> {
    let mut document: serde_yaml::Value = serde_yaml::from_str(text)
        .map_err(|_| AppError::Config("omp.errors.invalidYaml".into()))?;
    if document.is_null() {
        document = serde_yaml::Value::Mapping(Default::default());
    }
    if !document.is_mapping() {
        return Err(AppError::Config("omp.errors.invalidYaml".into()));
    }
    Ok(document)
}

pub(super) fn providers(document: &serde_yaml::Value) -> Result<IndexMap<String, Value>, AppError> {
    match document.get("providers") {
        None | Some(serde_yaml::Value::Null) => Ok(IndexMap::new()),
        Some(value) => serde_yaml::from_value(value.clone())
            .map_err(|_| AppError::Config("omp.errors.invalidYaml".into())),
    }
}

pub(super) fn manual_edit() -> AppError {
    AppError::Config("omp.errors.manualEdit".into())
}

/// A block mapping only. Never reserialize the user's document. Blank lines and comments
/// at the end of a node belong to the surrounding text and survive replacement/removal.
pub(super) fn edit_provider(
    text: &str,
    id: &str,
    replacement: Option<&Value>,
) -> Result<String, AppError> {
    if text.contains('\t') {
        return Err(manual_edit());
    }
    let document = parse(text).map_err(|_| manual_edit())?;
    let mut intended = providers(&document)?;
    if let Some(value) = replacement {
        validate_provider(id, value)?;
        intended.insert(id.into(), value.clone());
    } else {
        intended.shift_remove(id);
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut offsets = Vec::new();
    let mut offset = 0;
    for line in &lines {
        offsets.push(offset);
        offset += line.len();
    }
    offsets.push(offset);
    let mut header = None;
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with(' ') || line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line.trim() == "---" {
            continue;
        }
        if line.trim() == "..." {
            return Err(manual_edit());
        }
        if mapping_key(line)? == "providers" {
            header = Some(i);
        }
    }
    let mut output = text.to_string();
    let (start, end, indent) = if let Some(header) = header {
        let line = lines[header];
        let (_, tail) = line.split_once(':').ok_or_else(manual_edit)?;
        let tail = tail.split('#').next().unwrap_or_default().trim();
        // omp writes an empty flow mapping (`providers: {}`) on first run.
        let empty_flow = tail == "{}";
        if !matches!(tail, "" | "null" | "~") && !empty_flow {
            return Err(manual_edit());
        }
        let end = ((header + 1)..lines.len())
            .find(|&i| {
                !lines[i].starts_with(' ')
                    && !lines[i].trim().is_empty()
                    && !lines[i].trim_start().starts_with('#')
            })
            .unwrap_or(lines.len());
        let mut indent = None;
        let mut children = Vec::new();
        for (i, line) in lines.iter().enumerate().take(end).skip(header + 1) {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            reject_yaml_tokens(line)?;
            let spaces = line.len() - line.trim_start_matches(' ').len();
            let child_indent = *indent.get_or_insert(spaces);
            if spaces < child_indent {
                return Err(manual_edit());
            }
            if spaces == child_indent {
                if line.trim() == "{}" {
                    children.push((i, String::new()));
                    continue;
                }
                let key = mapping_key(line.trim_start())?;
                if key == "<<" {
                    return Err(manual_edit());
                }
                children.push((i, key));
            }
        }
        let indent = indent.unwrap_or(2);
        let mut start = end;
        while start > header + 1
            && (lines[start - 1].trim().is_empty()
                || lines[start - 1].trim_start().starts_with('#'))
        {
            start -= 1;
        }
        let mut stop = start;
        if let Some(index) = children
            .iter()
            .position(|(_, key)| key == id || key.is_empty())
        {
            start = children[index].0;
            stop = children.get(index + 1).map(|c| c.0).unwrap_or(end);
            while stop > start + 1
                && (lines[stop - 1].trim().is_empty()
                    || lines[stop - 1].trim_start().starts_with('#'))
            {
                stop -= 1;
            }
        }
        if !tail.is_empty() {
            // Normalize only the providers header when its value is null. Edit the
            // provider range first: the header rewrite changes its length.
            let colon = line.find(':').ok_or_else(manual_edit)?;
            let suffix = line
                .find('#')
                .map(|i| format!(" {}", &line[i..]))
                .unwrap_or_else(|| "\n".into());
            let mut original = text.to_string();
            let emitted = emit_provider(id, replacement, indent)?;
            original.replace_range(offsets[start]..offsets[stop], &emitted);
            original.replace_range(
                offsets[header]..offsets[header + 1],
                &format!("{}:{}", &line[..colon], suffix),
            );
            verify_edit(&original, &intended)?;
            return Ok(original);
        }
        (offsets[start], offsets[stop], indent)
    } else {
        if replacement.is_none() {
            return Ok(output);
        }
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str("providers:\n");
        (output.len(), output.len(), 2)
    };
    let mut emitted = if intended.is_empty() {
        format!("{}{{}}\n", " ".repeat(indent))
    } else {
        emit_provider(id, replacement, indent)?
    };
    if start == end && !output[..start].is_empty() && !output[..start].ends_with('\n') {
        emitted.insert(0, '\n');
    }
    output.replace_range(start..end, &emitted);
    verify_edit(&output, &intended)?;
    Ok(output)
}

pub(super) fn emit_provider(
    id: &str,
    value: Option<&Value>,
    indent: usize,
) -> Result<String, AppError> {
    let Some(value) = value else {
        return Ok(String::new());
    };
    let yaml =
        serde_yaml::to_string(&IndexMap::from([(id, value)])).map_err(|_| invalid_provider())?;
    Ok(yaml
        .lines()
        .map(|line| format!("{}{line}\n", " ".repeat(indent)))
        .collect())
}

pub(super) fn verify_edit(text: &str, intended: &IndexMap<String, Value>) -> Result<(), AppError> {
    if providers(&parse(text)?)? != *intended {
        return Err(manual_edit());
    }
    Ok(())
}

pub(super) fn mapping_key(line: &str) -> Result<String, AppError> {
    // Find the mapping delimiter outside a quoted key (provider IDs are opaque).
    let mut quote = None;
    let mut escaped = false;
    let mut colon = None;
    for (index, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote == Some('"') && c == '\\' {
            escaped = true;
            continue;
        }
        if quote == Some(c) {
            quote = None;
            continue;
        }
        if quote.is_some() {
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            ':' => {
                colon = Some(index);
                break;
            }
            _ => {}
        }
    }
    let colon = colon.ok_or_else(manual_edit)?;
    let header = format!("{}: null", &line[..colon]);
    let mapping: serde_yaml::Mapping = serde_yaml::from_str(&header).map_err(|_| manual_edit())?;
    mapping
        .keys()
        .next()
        .and_then(serde_yaml::Value::as_str)
        .map(str::to_string)
        .ok_or_else(manual_edit)
}

/// Anchors, aliases, tags and merge keys can't be edited as text without breaking a
/// reference elsewhere; refuse them before writing.
pub(super) fn reject_yaml_tokens(line: &str) -> Result<(), AppError> {
    if has_yaml_reference_tokens(line) {
        return Err(manual_edit());
    }
    Ok(())
}

/// Whether a YAML line has an anchor, alias, tag or merge key outside quotes and comments.
/// `&`, `*` and `!` are only YAML indicators where a node starts: inside a plain scalar
/// (`name: Search & Fetch`, which serde_yaml and Bun both write unquoted) they are
/// ordinary text.
pub fn has_yaml_reference_tokens(line: &str) -> bool {
    let mut quote = None;
    let mut escaped = false;
    // A node may start here: line start, after `:`, a flow opener or `,`, and after a
    // `- `/`? ` entry marker that itself sits where a node starts. Whitespace keeps the
    // state; any other character is node content.
    let mut node_start = true;
    // `#` starts a comment only at line start or after whitespace.
    let mut after_space = true;
    let mut previous = [' '; 2];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote == Some('"') && c == '\\' {
            escaped = true;
            continue;
        }
        if quote == Some('\'') && c == '\'' && chars.peek() == Some(&'\'') {
            // `''` is an escaped quote inside a single-quoted scalar.
            chars.next();
            continue;
        }
        if quote == Some(c) {
            quote = None;
            node_start = false;
            after_space = false;
            continue;
        }
        if quote.is_some() {
            continue;
        }
        if c == ':' && previous == ['<', '<'] {
            return true;
        }
        match c {
            '#' if after_space => break,
            '"' | '\'' if node_start => quote = Some(c),
            '&' | '*' | '!' if node_start => return true,
            _ => {}
        }
        previous = [previous[1], c];
        after_space = c.is_whitespace();
        if !c.is_whitespace() {
            let entry_marker = node_start
                && matches!(c, '-' | '?')
                && chars.peek().is_none_or(|next| next.is_whitespace());
            node_start = entry_marker || matches!(c, ':' | '[' | '{' | ',');
        }
    }
    false
}
