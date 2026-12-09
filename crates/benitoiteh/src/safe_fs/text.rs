//! ファイル操作の英語の診断をまとめる（設計書 01-03「Common rules for tool definitions」）。

pub const INVALID_PATH: &str =
    "Use a nonempty relative path without empty, dot, parent, or NUL components.";
pub const OUTSIDE_SCOPE: &str = "Path resolves outside the scope. Choose a path inside the scope.";
pub const INTERMEDIATE_SYMLINK: &str =
    "Path contains a symbolic link that cannot be followed safely.";
pub const FINAL_SYMLINK: &str = "Cannot write to a symbolic link. Choose a regular file.";
pub const MULTIPLE_HARD_LINKS: &str = "Cannot replace a file with multiple hard links.";
pub const NOT_REGULAR_FILE: &str = "Cannot replace this entry. Choose a regular file.";
pub const ALREADY_EXISTS: &str = "Entry already exists.";
pub const NOT_FOUND: &str = "Entry does not exist.";
pub const IO_ERROR: &str = "Filesystem operation failed.";
pub const BENEATH_UNSUPPORTED: &str =
    "The OS did not enforce confined path resolution; cannot start safely.";
#[cfg(target_os = "macos")]
pub const UNIQUE_UNSUPPORTED: &str = "The OS did not enforce O_UNIQUE; cannot start safely.";
pub const TEMPORARY_COLLISIONS: &str =
    "Could not create an exclusive temporary file after repeated name collisions.";

pub const NOFOLLOW_UNSUPPORTED: &str =
    "The operating system does not enforce no-symlink resolution.";
pub const IGNORE_INVALID: &str = "The .gitignore is not a regular file of an allowed size.";
pub const IGNORE_STOPPED: &str = "Reading .gitignore was interrupted.";
