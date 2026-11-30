use super::*;

use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
#[test]
fn windows_shell_compatible_path_strips_verbatim_prefixes() {
    assert_eq!(
        windows_shell_compatible_path(Path::new(r"\\?\C:\tools\codex.cmd")),
        PathBuf::from(r"C:\tools\codex.cmd")
    );
    assert_eq!(
        windows_shell_compatible_path(Path::new(r"\\?\UNC\server\share\tools\codex.cmd")),
        PathBuf::from(r"\\server\share\tools\codex.cmd")
    );
    assert_eq!(
        windows_shell_compatible_path(Path::new(r"C:\tools\codex.cmd")),
        PathBuf::from(r"C:\tools\codex.cmd")
    );
}
