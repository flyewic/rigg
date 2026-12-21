//! External savegame symlink orchestration, CoW snapshots, and `ludusavi` backup/restore.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use rigg_core::{PlannedSaveMount, sanitize_save_slug};

use crate::EngineError;

/// Outcome of ensuring a single [`PlannedSaveMount`] symlink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveMountAction {
    /// Symlink already pointed at the external save directory.
    AlreadyLinked,
    /// Fresh symlink created (prefix path did not exist yet).
    Linked,
    /// Existing prefix saves were moved to the empty external directory and symlinked.
    MigratedAndLinked,
    /// External directory already had saves, so the prefix path was backed up before symlinking.
    BackedUpAndLinked {
        /// Backup path created beside the prefix path.
        backup_path: PathBuf,
    },
}

/// Returns the default base directory for external savegames (`$RIGG_SAVES_DIR` or
/// `$XDG_DATA_HOME/rigg/saves`).
#[must_use]
pub fn default_saves_dir() -> Option<String> {
    if let Ok(env_dir) = std::env::var("RIGG_SAVES_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    dirs::data_local_dir().map(|base| base.join("rigg").join("saves").display().to_string())
}

/// Returns the default `ludusavi` backup directory under `saves_dir` (`<saves_dir>/.ludusavi`).
#[must_use]
pub fn default_ludusavi_backup_dir(saves_dir: &str) -> PathBuf {
    Path::new(saves_dir).join(".ludusavi")
}

/// Ensures every [`PlannedSaveMount`] is symlinked safely from its prefix path to its external path.
///
/// # Errors
///
/// Returns [`EngineError`] if a prefix path is symlinked to an unexpected target or a filesystem
/// operation fails.
pub fn sync_save_mounts(
    mounts: &[PlannedSaveMount],
) -> Result<Vec<(PlannedSaveMount, SaveMountAction)>, EngineError> {
    let mut results = Vec::with_capacity(mounts.len());
    for mount in mounts {
        let action = sync_single_mount(mount)?;
        results.push((mount.clone(), action));
    }
    Ok(results)
}

fn sync_single_mount(mount: &PlannedSaveMount) -> Result<SaveMountAction, EngineError> {
    let prefix_path = Path::new(&mount.prefix_path);
    let external_path = Path::new(&mount.external_path);

    fs::create_dir_all(external_path).map_err(|source| EngineError::WriteConfig {
        path: external_path.to_path_buf(),
        source,
    })?;

    match fs::symlink_metadata(prefix_path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let existing_target =
                fs::read_link(prefix_path).map_err(|source| EngineError::ReadConfig {
                    path: prefix_path.to_path_buf(),
                    source,
                })?;
            if existing_target == external_path {
                Ok(SaveMountAction::AlreadyLinked)
            } else {
                Err(EngineError::ToolFailed {
                    tool: "saves".to_owned(),
                    detail: format!(
                        "`{}` is already a symlink pointing to `{}` (expected `{}`)",
                        prefix_path.display(),
                        existing_target.display(),
                        external_path.display()
                    ),
                })
            }
        }
        Ok(meta) => {
            if !meta.is_dir() {
                return Err(EngineError::ToolFailed {
                    tool: "saves".to_owned(),
                    detail: format!(
                        "`{}` is a regular file, not a directory; declare its parent directory in `saves` instead",
                        prefix_path.display()
                    ),
                });
            }
            if is_dir_empty(external_path)? {
                move_dir_into_external(prefix_path, external_path)?;
                create_symlink(external_path, prefix_path)?;
                Ok(SaveMountAction::MigratedAndLinked)
            } else {
                let backup_path = backup_prefix_entry(prefix_path)?;
                create_symlink(external_path, prefix_path)?;
                Ok(SaveMountAction::BackedUpAndLinked { backup_path })
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = prefix_path.parent() {
                fs::create_dir_all(parent).map_err(|source| EngineError::WriteConfig {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            create_symlink(external_path, prefix_path)?;
            Ok(SaveMountAction::Linked)
        }
        Err(source) => Err(EngineError::ReadConfig {
            path: prefix_path.to_path_buf(),
            source,
        }),
    }
}

/// Creates a timestamped copy-on-write snapshot of `<saves_dir>/<game_slug>` under
/// `<saves_dir>/.snapshots/<game_slug>/<timestamp>` using `cp -a --reflink=auto`.
///
/// # Errors
///
/// Returns [`EngineError`] if the game's save directory does not exist or `cp` fails.
pub fn snapshot_game_saves(saves_dir: &str, game_name: &str) -> Result<PathBuf, EngineError> {
    let slug = sanitize_save_slug(game_name);
    let source_dir = Path::new(saves_dir).join(&slug);
    if !source_dir.exists() {
        return Err(EngineError::ToolFailed {
            tool: "saves".to_owned(),
            detail: format!("no external saves directory at `{}`", source_dir.display()),
        });
    }

    let snap_parent = Path::new(saves_dir).join(".snapshots").join(&slug);
    fs::create_dir_all(&snap_parent).map_err(|source| EngineError::WriteConfig {
        path: snap_parent.clone(),
        source,
    })?;

    let base_stamp = unix_timestamp_string();
    let mut dest_dir = snap_parent.join(&base_stamp);
    let mut seq = 1_u32;
    while dest_dir.exists() {
        dest_dir = snap_parent.join(format!("{base_stamp}-{seq}"));
        seq += 1;
    }

    let output = Command::new("cp")
        .arg("-a")
        .arg("--reflink=auto")
        .arg("-T")
        .arg(&source_dir)
        .arg(&dest_dir)
        .output()
        .map_err(|source| EngineError::ToolFailed {
            tool: "cp".to_owned(),
            detail: format!("failed to spawn cp for snapshot: {source}"),
        })?;

    if !output.status.success() {
        return Err(EngineError::ToolFailed {
            tool: "cp".to_owned(),
            detail: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }

    Ok(dest_dir)
}

/// Runs `ludusavi backup` for `game_title` into `backup_dir`.
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if `ludusavi` fails to spawn or exits non-zero.
pub fn run_ludusavi_backup(
    ludusavi_bin: &str,
    game_title: &str,
    backup_dir: &Path,
    wineprefix: Option<&str>,
) -> Result<(), EngineError> {
    fs::create_dir_all(backup_dir).map_err(|source| EngineError::WriteConfig {
        path: backup_dir.to_path_buf(),
        source,
    })?;
    run_ludusavi_subcommand(ludusavi_bin, "backup", game_title, backup_dir, wineprefix)
}

/// Runs `ludusavi restore` for `game_title` from `backup_dir`.
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if `ludusavi` fails to spawn or exits non-zero.
pub fn run_ludusavi_restore(
    ludusavi_bin: &str,
    game_title: &str,
    backup_dir: &Path,
) -> Result<(), EngineError> {
    run_ludusavi_subcommand(ludusavi_bin, "restore", game_title, backup_dir, None)
}

fn run_ludusavi_subcommand(
    ludusavi_bin: &str,
    subcommand: &str,
    game_title: &str,
    backup_dir: &Path,
    wineprefix: Option<&str>,
) -> Result<(), EngineError> {
    let mut cmd = Command::new(ludusavi_bin);
    cmd.arg(subcommand)
        .arg("--force")
        .arg("--path")
        .arg(backup_dir);
    if subcommand == "backup"
        && let Some(pfx) = wineprefix
        && !pfx.trim().is_empty()
    {
        cmd.arg("--wine-prefix").arg(pfx);
    }
    cmd.arg("--").arg(game_title);

    let status = cmd.status().map_err(|source| EngineError::ToolFailed {
        tool: ludusavi_bin.to_owned(),
        detail: format!("failed to spawn `{ludusavi_bin} {subcommand}`: {source}"),
    })?;

    if !status.success() {
        return Err(EngineError::ToolFailed {
            tool: ludusavi_bin.to_owned(),
            detail: format!("`{ludusavi_bin} {subcommand}` exited with {status}"),
        });
    }

    Ok(())
}

fn create_symlink(target: &Path, link: &Path) -> Result<(), EngineError> {
    symlink(target, link).map_err(|source| EngineError::WriteConfig {
        path: link.to_path_buf(),
        source,
    })
}

fn is_dir_empty(path: &Path) -> Result<bool, EngineError> {
    let mut entries = fs::read_dir(path).map_err(|source| EngineError::ReadConfig {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(entries.next().is_none())
}

fn move_dir_into_external(prefix_path: &Path, external_path: &Path) -> Result<(), EngineError> {
    // Remove the empty external dir first so a same-FS rename works atomically.
    fs::remove_dir(external_path).map_err(|source| EngineError::WriteConfig {
        path: external_path.to_path_buf(),
        source,
    })?;
    if fs::rename(prefix_path, external_path).is_ok() {
        return Ok(());
    }

    // Cross-filesystem fallback: stage into a sibling directory and rename atomically on success
    // so a mid-copy failure never leaves a half-populated `external_path`.
    let name = external_path
        .file_name()
        .map_or_else(|| "save".to_owned(), |n| n.to_string_lossy().into_owned());
    let staging =
        external_path.with_file_name(format!("{name}.rigg-migrating.{}", std::process::id()));
    fs::create_dir_all(&staging).map_err(|source| EngineError::WriteConfig {
        path: staging.clone(),
        source,
    })?;

    if let Err(err) = copy_dir_recursive(prefix_path, &staging) {
        drop(fs::remove_dir_all(&staging));
        return Err(err);
    }
    if let Err(source) = fs::rename(&staging, external_path) {
        drop(fs::remove_dir_all(&staging));
        return Err(EngineError::WriteConfig {
            path: external_path.to_path_buf(),
            source,
        });
    }
    fs::remove_dir_all(prefix_path).map_err(|source| EngineError::WriteConfig {
        path: prefix_path.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), EngineError> {
    let entries = fs::read_dir(src).map_err(|source| EngineError::ReadConfig {
        path: src.to_path_buf(),
        source,
    })?;
    for entry_res in entries {
        let entry = entry_res.map_err(|source| EngineError::ReadConfig {
            path: src.to_path_buf(),
            source,
        })?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|source| EngineError::ReadConfig {
                path: src_path.clone(),
                source,
            })?;
        if file_type.is_dir() {
            fs::create_dir_all(&dst_path).map_err(|source| EngineError::WriteConfig {
                path: dst_path.clone(),
                source,
            })?;
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_symlink() {
            let link_target =
                fs::read_link(&src_path).map_err(|source| EngineError::ReadConfig {
                    path: src_path,
                    source,
                })?;
            create_symlink(&link_target, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path).map_err(|source| EngineError::WriteConfig {
                path: dst_path,
                source,
            })?;
        }
    }
    Ok(())
}

fn backup_prefix_entry(prefix_path: &Path) -> Result<PathBuf, EngineError> {
    let stamp = unix_timestamp_string();
    let name = prefix_path
        .file_name()
        .map_or_else(|| "save".to_owned(), |n| n.to_string_lossy().into_owned());
    let backup_path = prefix_path.with_file_name(format!("{name}.rigg-pre-link.{stamp}"));
    fs::rename(prefix_path, &backup_path).map_err(|source| EngineError::WriteConfig {
        path: backup_path.clone(),
        source,
    })?;
    Ok(backup_path)
}

fn unix_timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    secs.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rigg_core::plan_save_mounts;

    #[test]
    fn links_migrates_and_backs_up_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let saves_dir = tmp.path().join("saves");
        let pfx = tmp.path().join("pfx");

        // 1. Fresh prefix -> Linked + AlreadyLinked on repeat.
        let mounts = plan_save_mounts(
            &saves_dir.display().to_string(),
            "elden-ring",
            &pfx.display().to_string(),
            &["<appdata>/EldenRing".into()],
        );
        let first = sync_save_mounts(&mounts).unwrap();
        assert_eq!(first[0].1, SaveMountAction::Linked);
        assert!(Path::new(&mounts[0].prefix_path).is_symlink());

        let second = sync_save_mounts(&mounts).unwrap();
        assert_eq!(second[0].1, SaveMountAction::AlreadyLinked);

        // 2. Existing prefix saves with empty external dir -> MigratedAndLinked.
        let pfx2 = tmp.path().join("pfx2");
        let mounts2 = plan_save_mounts(
            &saves_dir.display().to_string(),
            "cyberpunk",
            &pfx2.display().to_string(),
            &["<documents>/CP77".into()],
        );
        fs::create_dir_all(&mounts2[0].prefix_path).unwrap();
        fs::write(Path::new(&mounts2[0].prefix_path).join("save.dat"), "hello").unwrap();

        let migrated = sync_save_mounts(&mounts2).unwrap();
        assert_eq!(migrated[0].1, SaveMountAction::MigratedAndLinked);
        assert_eq!(
            fs::read_to_string(Path::new(&mounts2[0].external_path).join("save.dat")).unwrap(),
            "hello"
        );
        assert!(Path::new(&mounts2[0].prefix_path).is_symlink());

        // 3. Existing prefix saves when external dir already has files -> BackedUpAndLinked.
        fs::remove_file(&mounts2[0].prefix_path).unwrap();
        fs::create_dir_all(&mounts2[0].prefix_path).unwrap();
        fs::write(
            Path::new(&mounts2[0].prefix_path).join("conflict.dat"),
            "old",
        )
        .unwrap();

        let backed = sync_save_mounts(&mounts2).unwrap();
        assert!(matches!(
            backed[0].1,
            SaveMountAction::BackedUpAndLinked { .. }
        ));
        if let SaveMountAction::BackedUpAndLinked { backup_path } = &backed[0].1 {
            assert!(backup_path.join("conflict.dat").exists());
        }

        // 4. Snapshot creates a CoW copy under .snapshots/cyberpunk/<ts>.
        let snap = snapshot_game_saves(&saves_dir.display().to_string(), "cyberpunk").unwrap();
        assert!(snap.join("0-cp77").join("save.dat").exists());
    }
}
