//! Safe filesystem mutations: copy, move, delete, rename, create folder.
//!
//! Guarantees:
//! * Existing files are never overwritten: name clashes get a " - Copy" suffix.
//! * A folder can't be copied/moved into itself.
//! * Deletion goes to the Recycle Bin unless permanent deletion was explicitly requested.
//! * Every function reports failures as messages instead of panicking.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use crate::filesystem::friendly_error;

/// What the user copied or cut.
#[derive(Clone, Debug)]
pub struct ClipboardState {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// Result of a (possibly partially failed) batch operation.
#[derive(Default, Debug)]
pub struct OpOutcome {
    pub message: String,
    pub errors: Vec<String>,
    /// New locations of the items, so the UI can select them afterwards.
    pub resulting_paths: Vec<PathBuf>,
    /// Directories whose content changed (tabs showing them should reload).
    pub affected_dirs: HashSet<PathBuf>,
}

impl OpOutcome {
    pub fn is_failure(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Rejects names Windows (and most other filesystems) cannot store.
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("The name cannot be empty.".into());
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Names cannot end with a space or a period.".into());
    }
    if name.chars().any(|c| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
    }) {
        return Err("A name can't contain any of these characters:  \\ / : * ? \" < > |".into());
    }
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name.split('.').next().unwrap_or(name).to_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return Err(format!("\"{stem}\" is a reserved system name."));
    }
    Ok(())
}

/// Finds a name inside `dir` that does not exist yet: `name`, `name - Copy`, `name - Copy (2)`, ...
pub fn unique_destination(dir: &Path, original: &OsStr, is_dir: bool) -> PathBuf {
    let direct = dir.join(original);
    if fs::symlink_metadata(&direct).is_err() {
        return direct;
    }
    let as_path = Path::new(original);
    // Folders keep dots in their name ("v1.2"); only split extensions for files.
    let (stem, ext) = if is_dir {
        (original.to_string_lossy().into_owned(), None)
    } else {
        (
            as_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| original.to_string_lossy().into_owned()),
            as_path
                .extension()
                .map(|e| e.to_string_lossy().into_owned()),
        )
    };
    for n in 1u32.. {
        let suffix = if n == 1 {
            " - Copy".to_owned()
        } else {
            format!(" - Copy ({n})")
        };
        let candidate = match &ext {
            Some(ext) => format!("{stem}{suffix}.{ext}"),
            None => format!("{stem}{suffix}"),
        };
        let path = dir.join(candidate);
        if fs::symlink_metadata(&path).is_err() {
            return path;
        }
    }
    direct // unreachable in practice
}

/// Copies one file without ever replacing an existing destination (`create_new`).
fn copy_file_no_overwrite(src: &Path, dst: &Path) -> io::Result<()> {
    let mut input = File::open(src)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(dst)?;
    io::copy(&mut input, &mut output)?;
    // Best effort: keep read-only flags etc.
    if let Ok(meta) = input.metadata() {
        let _ = fs::set_permissions(dst, meta.permissions());
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path, errors: &mut Vec<String>) -> io::Result<()> {
    fs::create_dir(dst)?;
    for item in fs::read_dir(src)? {
        let item = match item {
            Ok(i) => i,
            Err(e) => {
                errors.push(friendly_error(&e, src));
                continue;
            }
        };
        let from = item.path();
        let to = dst.join(item.file_name());
        let file_type = match item.file_type() {
            Ok(t) => t,
            Err(e) => {
                errors.push(friendly_error(&e, &from));
                continue;
            }
        };
        if file_type.is_symlink() {
            // Skipping link targets avoids infinite recursion through directory loops.
            errors.push(format!("Skipped link \"{}\".", from.display()));
        } else if file_type.is_dir() {
            if let Err(e) = copy_dir_recursive(&from, &to, errors) {
                errors.push(friendly_error(&e, &from));
            }
        } else if let Err(e) = copy_file_no_overwrite(&from, &to) {
            errors.push(friendly_error(&e, &from));
        }
    }
    Ok(())
}

fn is_cross_device(err: &io::Error) -> bool {
    // ERROR_NOT_SAME_DEVICE on Windows, EXDEV on Unix.
    matches!(err.raw_os_error(), Some(17) if cfg!(windows))
        || matches!(err.raw_os_error(), Some(18) if cfg!(unix))
}

/// Copies or moves each of `items` into `dest_dir`.
pub fn paste(items: &[PathBuf], dest_dir: &Path, cut: bool) -> OpOutcome {
    let mut out = OpOutcome::default();
    let mut renamed = 0usize;
    let mut done = 0usize;

    for src in items {
        let Some(file_name) = src.file_name() else {
            out.errors
                .push(format!("Can't copy \"{}\".", src.display()));
            continue;
        };
        let meta = match fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => {
                out.errors.push(friendly_error(&e, src));
                continue;
            }
        };
        let is_dir = fs::metadata(src)
            .map(|m| m.is_dir())
            .unwrap_or(meta.is_dir());

        if is_dir && dest_dir.starts_with(src) {
            out.errors.push(format!(
                "Can't {} \"{}\" into itself.",
                if cut { "move" } else { "copy" },
                src.display()
            ));
            continue;
        }
        if cut && src.parent() == Some(dest_dir) {
            // Moving to where it already is: nothing to do, and not an error.
            out.resulting_paths.push(src.clone());
            continue;
        }

        let target = unique_destination(dest_dir, file_name, is_dir);
        if target.file_name() != Some(file_name) {
            renamed += 1;
        }

        let result: io::Result<()> = if cut {
            match fs::rename(src, &target) {
                Ok(()) => Ok(()),
                Err(e) if is_cross_device(&e) => {
                    // Different drive: copy, then delete the original only if the copy was clean.
                    let mut copy_errors = Vec::new();
                    let copied = if is_dir {
                        copy_dir_recursive(src, &target, &mut copy_errors)
                    } else {
                        copy_file_no_overwrite(src, &target)
                    };
                    match copied {
                        Ok(()) if copy_errors.is_empty() => {
                            if is_dir {
                                fs::remove_dir_all(src)
                            } else {
                                fs::remove_file(src)
                            }
                        }
                        Ok(()) => {
                            out.errors.extend(copy_errors);
                            out.errors.push(format!(
                                "\"{}\" was copied with problems, so the original was kept.",
                                src.display()
                            ));
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                Err(e) => Err(e),
            }
        } else if is_dir {
            let mut copy_errors = Vec::new();
            let r = copy_dir_recursive(src, &target, &mut copy_errors);
            out.errors.extend(copy_errors);
            r
        } else {
            copy_file_no_overwrite(src, &target)
        };

        match result {
            Ok(()) => {
                done += 1;
                if let Some(parent) = src.parent() {
                    out.affected_dirs.insert(parent.to_path_buf());
                }
                out.affected_dirs.insert(dest_dir.to_path_buf());
                out.resulting_paths.push(target);
            }
            Err(e) => out.errors.push(friendly_error(&e, src)),
        }
    }

    let verb = if cut { "Moved" } else { "Copied" };
    out.message = match (done, renamed) {
        (0, _) if out.errors.is_empty() => "Nothing to do.".to_owned(),
        (0, _) => format!("{} failed.", if cut { "Move" } else { "Copy" }),
        (n, 0) => format!("{verb} {n} item{}.", plural(n)),
        (n, r) => format!(
            "{verb} {n} item{} ({r} renamed to avoid overwriting).",
            plural(n)
        ),
    };
    out
}

/// Deletes items: Recycle Bin by default, irreversible removal only when `permanent` is set.
pub fn delete_items(paths: &[PathBuf], permanent: bool) -> OpOutcome {
    let mut out = OpOutcome::default();
    let mut deleted = 0usize;

    let mut remove_one = |path: &Path, out: &mut OpOutcome| {
        let result = if permanent {
            match fs::symlink_metadata(path) {
                Ok(m) if m.is_dir() => fs::remove_dir_all(path),
                Ok(_) => fs::remove_file(path),
                Err(e) => Err(e),
            }
        } else {
            trash::delete(path).map_err(|e| io::Error::other(e.to_string()))
        };
        match result {
            Ok(()) => {
                deleted += 1;
                if let Some(parent) = path.parent() {
                    out.affected_dirs.insert(parent.to_path_buf());
                }
            }
            Err(e) => out.errors.push(match e.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound => {
                    friendly_error(&e, path)
                }
                _ => format!("Could not delete \"{}\": {e}", path.display()),
            }),
        }
    };

    for path in paths {
        remove_one(path, &mut out);
    }

    out.message = if deleted == 0 {
        "Nothing was deleted.".to_owned()
    } else if permanent {
        format!("Permanently deleted {deleted} item{}.", plural(deleted))
    } else {
        format!(
            "Moved {deleted} item{} to the Recycle Bin.",
            plural(deleted)
        )
    };
    out
}

/// Creates "New folder", "New folder (2)", ... inside `dir`.
pub fn create_folder(dir: &Path) -> Result<PathBuf, String> {
    for n in 1u32..1000 {
        let name = if n == 1 {
            "New folder".to_owned()
        } else {
            format!("New folder ({n})")
        };
        let path = dir.join(name);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(friendly_error(&e, dir)),
        }
    }
    Err("Could not find a free folder name.".into())
}

/// Renames `path` to `new_name` inside the same folder. Refuses to replace anything.
pub fn rename_item(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name = new_name.trim();
    validate_name(new_name)?;
    let parent = path.parent().ok_or("This item cannot be renamed.")?;
    let target = parent.join(new_name);
    if target == path {
        return Ok(target);
    }
    // On case-insensitive filesystems "a.txt" -> "A.txt" "exists" but is the same file; allow it.
    let same_file_different_case = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase() == new_name.to_lowercase())
        .unwrap_or(false);
    if !same_file_different_case && fs::symlink_metadata(&target).is_ok() {
        return Err(format!("\"{new_name}\" already exists in this folder."));
    }
    fs::rename(path, &target).map_err(|e| friendly_error(&e, path))?;
    Ok(target)
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rx_ops_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn name_validation() {
        assert!(validate_name("ok.txt").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("bad?").is_err());
        assert!(validate_name("trailing.").is_err());
        assert!(validate_name("con.txt").is_err());
        assert!(validate_name("console.txt").is_ok());
    }

    #[test]
    fn copy_never_overwrites() {
        let dir = scratch("copy");
        fs::write(dir.join("a.txt"), b"original").unwrap();
        let out = paste(&[dir.join("a.txt")], &dir, false);
        assert!(!out.is_failure(), "{:?}", out.errors);
        assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"original");
        assert_eq!(fs::read(dir.join("a - Copy.txt")).unwrap(), b"original");
        let out = paste(&[dir.join("a.txt")], &dir, false);
        assert!(
            dir.join("a - Copy (2).txt").exists(),
            "{:?}",
            out.resulting_paths
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_and_recursive_copy() {
        let root = scratch("move");
        fs::create_dir_all(root.join("src/inner")).unwrap();
        fs::write(root.join("src/inner/f.txt"), b"data").unwrap();
        fs::create_dir(root.join("dst")).unwrap();

        let out = paste(&[root.join("src")], &root.join("dst"), false);
        assert!(!out.is_failure(), "{:?}", out.errors);
        assert_eq!(fs::read(root.join("dst/src/inner/f.txt")).unwrap(), b"data");
        assert!(root.join("src").exists(), "copy keeps the source");

        let out = paste(&[root.join("src")], &root.join("dst"), true);
        assert!(!out.is_failure(), "{:?}", out.errors);
        assert!(!root.join("src").exists(), "move removes the source");
        assert!(
            root.join("dst/src - Copy/inner/f.txt").exists(),
            "clash was renamed, not overwritten"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cannot_copy_folder_into_itself() {
        let root = scratch("self");
        fs::create_dir_all(root.join("a/b")).unwrap();
        let out = paste(&[root.join("a")], &root.join("a/b"), false);
        assert!(out.is_failure());
        assert!(out.errors[0].contains("into itself"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rename_rules() {
        let dir = scratch("rename");
        fs::write(dir.join("one.txt"), b"1").unwrap();
        fs::write(dir.join("two.txt"), b"2").unwrap();
        assert!(
            rename_item(&dir.join("one.txt"), "two.txt").is_err(),
            "must not replace"
        );
        assert_eq!(fs::read(dir.join("two.txt")).unwrap(), b"2");
        let renamed = rename_item(&dir.join("one.txt"), "three.txt").unwrap();
        assert!(renamed.exists());
        assert!(rename_item(&renamed, "bad|name").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_creation_and_permanent_delete() {
        let dir = scratch("mk");
        let a = create_folder(&dir).unwrap();
        let b = create_folder(&dir).unwrap();
        assert_eq!(a.file_name().unwrap(), "New folder");
        assert_eq!(b.file_name().unwrap(), "New folder (2)");
        fs::write(a.join("x"), b"x").unwrap();
        let out = delete_items(&[a.clone(), b.clone()], true);
        assert!(!out.is_failure(), "{:?}", out.errors);
        assert!(!a.exists() && !b.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
