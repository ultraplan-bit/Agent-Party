use super::*;

#[test]
fn unix_path() {
    assert_eq!(
        parent_dir("/Users/me/.volta/bin/codex"),
        "/Users/me/.volta/bin"
    );
}

#[test]
fn windows_backslash() {
    assert_eq!(
        parent_dir("C:\\Users\\me\\AppData\\Local\\Volta\\bin\\codex.exe"),
        "C:\\Users\\me\\AppData\\Local\\Volta\\bin"
    );
}

#[test]
fn mixed_separators_takes_rightmost() {
    // Windows 上 `Path::join` 与字符串拼接可能产出混合分隔符;取**两种之中最右
    // 出现**的位置,而非"优先 `\`"——后者在混合时会取错父目录。
    assert_eq!(
        parent_dir("C:\\Users\\me/Code/openclaw\\codex.cmd"),
        "C:\\Users\\me/Code/openclaw"
    );
}

#[test]
fn no_separator_returns_empty() {
    // 无父目录 → 空串,锚定层据此返 None、回退静态命令。
    assert_eq!(parent_dir("codex"), "");
}

#[test]
fn separator_at_root_returns_empty() {
    // `/codex`:根目录是 index 0,`i > 0` 不满足 → 空串。同款行为对 Windows
    // 上的 `\codex` 也成立(实际不会出现,但语义对齐)。
    assert_eq!(parent_dir("/codex"), "");
    assert_eq!(parent_dir("\\codex"), "");
}
