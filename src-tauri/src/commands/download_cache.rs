//! 下载文件替换与旧缓存清理。

use std::path::{Path, PathBuf};

use log::info;

use super::utils::get_app_data_dir;
#[cfg(not(windows))]
use super::utils::get_exe_directory;

fn ensure_download_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(any(target_os = "macos", test))]
    {
        // 同时检查词法路径和最近的已存在父目录，覆盖新目录与资源符号链接。
        let in_bundle = |candidate: &std::path::Path| {
            candidate.ancestors().any(|ancestor| {
                ancestor
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
                    && ancestor.join("Contents/Info.plist").is_file()
            })
        };
        if in_bundle(path) {
            return Err("SIGNED_APP_WRITE_UNSUPPORTED".into());
        }
        for ancestor in path.ancestors() {
            if let Ok(resolved) = ancestor.canonicalize() {
                if in_bundle(&resolved) {
                    return Err("SIGNED_APP_WRITE_UNSUPPORTED".into());
                }
                break;
            }
        }
    }
    #[cfg(not(any(target_os = "macos", test)))]
    let _ = path;
    Ok(())
}

/// 递归清理目录内容，逐个删除文件和空目录，返回 (成功数, 失败数)。
/// 目录链接只删除链接本身，单个条目失败后继续清理其余条目。
pub fn cleanup_dir_contents(dir: &std::path::Path) -> (usize, usize) {
    let metadata = match dir.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (0, 0),
        Err(_) => return (0, 1),
    };
    // 与 WebView2 运行时目录检查一致，Windows 上同时识别 junction 等重解析点。
    #[cfg(windows)]
    let directory_link = {
        use std::os::windows::fs::MetadataExt;
        const DIRECTORY_REPARSE_POINT: u32 = 0x10 | 0x400;
        metadata.file_attributes() & DIRECTORY_REPARSE_POINT == DIRECTORY_REPARSE_POINT
    };
    #[cfg(not(windows))]
    let directory_link = false;

    if directory_link || metadata.file_type().is_symlink() {
        let result = if directory_link {
            std::fs::remove_dir(dir)
        } else {
            std::fs::remove_file(dir)
        };
        return match result {
            Ok(()) => (1, 0),
            Err(_) => (0, 1),
        };
    }

    let mut deleted = 0;
    let mut failed = 0;

    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return (0, 1),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        let path = entry.path();
        // file_type 不跟随链接，目录重解析点在递归入口检查后只删除链接本身。
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        if file_type.is_dir() || file_type.is_symlink() {
            let (d, f) = cleanup_dir_contents(&path);
            deleted += d;
            failed += f;
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => deleted += 1,
                Err(_) => failed += 1,
            }
        }
    }

    match std::fs::remove_dir(dir) {
        Ok(()) => deleted += 1,
        // 子条目失败导致目录非空时，其失败已经计数。
        Err(_) if failed == 0 => failed += 1,
        Err(_) => {}
    }

    (deleted, failed)
}

/// 获取 cache/old 目录路径（启动清理也使用此路径，保证与移入旧文件的位置一致）
pub fn get_old_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let dir = get_app_data_dir()?;
    #[cfg(not(windows))]
    let dir = get_exe_directory()?;
    old_dir_for_executable(&dir, get_app_data_dir)
}

fn old_dir_for_executable(
    exe_dir: &Path,
    app_data_dir: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    // macOS 的可执行文件可能在已签名的 .app 内，下载归档必须放在包外。
    // 包外便携程序仍使用同卷目录，避免旧文件移动到用户目录时跨文件系统失败。
    let root = if ensure_download_path(exe_dir).is_err() {
        app_data_dir()?
    } else {
        exe_dir.to_path_buf()
    };
    let old_dir = root.join("cache").join("old");
    ensure_download_path(&old_dir)?;
    Ok(old_dir)
}

pub fn move_to_old_folder(source: &std::path::Path) -> Result<(), String> {
    move_to_old_folder_dest(source).map(|_| ())
}

/// 将文件或目录移动到 cache/old，返回移动后的路径（源不存在时返回 None）
fn move_to_old_folder_dest(source: &Path) -> Result<Option<PathBuf>, String> {
    move_to_old_folder_in_dir(source, &get_old_dir()?)
}

fn move_to_old_folder_in_dir(source: &Path, old_dir: &Path) -> Result<Option<PathBuf>, String> {
    ensure_download_path(source)?;
    // 只有确认不存在才跳过；其他错误（如权限不足）不能当作不存在
    match source.symlink_metadata() {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法读取 [{}] 的文件信息: {}", source.display(), e)),
    }

    ensure_download_path(old_dir)?;
    std::fs::create_dir_all(old_dir)
        .map_err(|e| format!("无法创建 old 目录 [{}]: {}", old_dir.display(), e))?;

    let file_name = source
        .file_name()
        .ok_or_else(|| format!("无法获取文件名: {}", source.display()))?;

    let mut dest = old_dir.join(file_name);

    // 如果目标已存在，添加 .bak001 等后缀
    if dest.exists() {
        let base_name = file_name.to_string_lossy();
        for i in 1..=999 {
            let new_name = format!("{}.bak{:03}", base_name, i);
            dest = old_dir.join(&new_name);
            if !dest.exists() {
                break;
            }
        }
        // 如果 999 个备份都存在，覆盖最后的
    }

    // 执行移动（重命名）
    std::fs::rename(source, &dest).map_err(|e| {
        format!(
            "无法移动 [{}] -> [{}]: {}",
            source.display(),
            dest.display(),
            e
        )
    })?;

    info!("Moved to old: {} -> {}", source.display(), dest.display());
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "mxu-download-cache-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bundle_archives_use_app_data_while_portable_archives_stay_with_the_executable() {
        let temp = Fixture::new();
        let macos = temp.0.join("Host.app/Contents/MacOS");
        let app_data = temp.0.join("home/Library/Application Support/MXU");
        let portable = temp.0.join("external-volume/portable");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(macos.parent().unwrap().join("Info.plist"), b"identity").unwrap();
        assert_eq!(
            old_dir_for_executable(&macos, || Ok(app_data.clone())).unwrap(),
            app_data.join("cache/old")
        );
        assert_eq!(
            old_dir_for_executable(&portable, || panic!(
                "portable archives do not use app data"
            ))
            .unwrap(),
            portable.join("cache/old")
        );
        // 即便应用数据目录被错误设置在包内，也不允许归档或清理写入该目录。
        assert_eq!(
            old_dir_for_executable(&macos, || Ok(macos.clone())).unwrap_err(),
            "SIGNED_APP_WRITE_UNSUPPORTED"
        );
    }

    #[test]
    fn external_downloads_are_archived_and_rotated_without_overwriting() {
        let temp = Fixture::new();
        let source = temp.0.join("download.zip");
        let archive = temp.0.join("data/cache/old");

        std::fs::write(&source, b"original download").unwrap();
        let first = move_to_old_folder_in_dir(&source, &archive)
            .unwrap()
            .unwrap();
        assert_eq!(first, archive.join("download.zip"));
        assert!(!source.exists());

        std::fs::write(&source, b"replacement download").unwrap();
        let second = move_to_old_folder_in_dir(&source, &archive)
            .unwrap()
            .unwrap();
        assert_eq!(second, archive.join("download.zip.bak001"));
        assert!(!source.exists());
        assert_eq!(std::fs::read(&first).unwrap(), b"original download");
        assert_eq!(std::fs::read(&second).unwrap(), b"replacement download");
    }

    #[cfg(unix)]
    fn link_directory(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    #[cfg(windows)]
    fn link_directory(target: &Path, link: &Path) {
        use std::os::windows::process::CommandExt;

        // Junctions do not require the symbolic-link privilege on Windows CI.
        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path $env:MXU_TEST_LINK -Target $env:MXU_TEST_TARGET | Out-Null",
            ])
            .env("MXU_TEST_LINK", link)
            .env("MXU_TEST_TARGET", target)
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn cleanup_removes_nested_files_and_empty_directories() {
        let temp = Fixture::new();
        let archive = temp.0.join("old");
        std::fs::create_dir_all(archive.join("nested/empty")).unwrap();
        std::fs::write(archive.join("nested/old.bin"), b"old").unwrap();
        std::fs::write(archive.join("old.txt"), b"old").unwrap();

        assert_eq!(cleanup_dir_contents(&archive), (5, 0));
        assert!(!archive.exists());
        assert_eq!(cleanup_dir_contents(&archive), (0, 0));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn cleanup_unlinks_nested_directory_links_and_preserves_their_targets() {
        let temp = Fixture::new();
        let archive = temp.0.join("old");
        let user_data = temp.0.join("user-data");
        std::fs::create_dir_all(archive.join("resource")).unwrap();
        std::fs::create_dir(&user_data).unwrap();
        std::fs::write(user_data.join("profile.txt"), b"user profile").unwrap();
        std::fs::write(archive.join("resource/old.bin"), b"old").unwrap();
        link_directory(&user_data, &archive.join("resource/linked"));

        assert_eq!(cleanup_dir_contents(&archive), (4, 0));
        assert!(!archive.exists());
        assert_eq!(
            std::fs::read(user_data.join("profile.txt")).unwrap(),
            b"user profile"
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn cleanup_unlinks_the_archive_root_without_entering_its_target() {
        let temp = Fixture::new();
        let archive = temp.0.join("old");
        let user_data = temp.0.join("user-data");
        std::fs::create_dir(&user_data).unwrap();
        std::fs::write(user_data.join("profile.txt"), b"user profile").unwrap();
        link_directory(&user_data, &archive);

        assert_eq!(cleanup_dir_contents(&archive), (1, 0));
        assert!(archive.symlink_metadata().is_err());
        assert_eq!(
            std::fs::read(user_data.join("profile.txt")).unwrap(),
            b"user profile"
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn cleanup_removes_dangling_directory_links() {
        let temp = Fixture::new();
        let archive = temp.0.join("old");
        let target = temp.0.join("gone");
        std::fs::create_dir(&archive).unwrap();
        std::fs::create_dir(&target).unwrap();
        link_directory(&target, &archive.join("linked"));
        std::fs::remove_dir(&target).unwrap();

        assert_eq!(cleanup_dir_contents(&archive), (2, 0));
        assert!(!archive.exists());
    }

    #[cfg(windows)]
    #[test]
    fn cleanup_continues_after_an_exclusively_open_file() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = Fixture::new();
        let archive = temp.0.join("old");
        std::fs::create_dir(&archive).unwrap();
        for name in ["one.bin", "two.bin", "three.bin"] {
            std::fs::write(archive.join(name), b"old").unwrap();
        }
        // Lock the first enumerated entry so an early-aborting cleanup leaves siblings behind.
        let locked_path = std::fs::read_dir(&archive)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let locked = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked_path)
            .unwrap();

        assert_eq!(cleanup_dir_contents(&archive), (2, 1));
        let remaining: Vec<_> = std::fs::read_dir(&archive)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(remaining, [locked_path]);
        drop(locked);
        assert_eq!(cleanup_dir_contents(&archive), (2, 0));
        assert!(!archive.exists());
    }

    #[cfg(unix)]
    #[test]
    fn aliases_into_an_app_bundle_are_also_protected() {
        let temp = Fixture::new();
        let bundle = temp.0.join("Host.app");
        std::fs::create_dir_all(bundle.join("Contents/Resources")).unwrap();
        std::fs::write(bundle.join("Contents/Info.plist"), b"identity").unwrap();
        let alias = temp.0.join("alias");
        std::os::unix::fs::symlink(bundle.join("Contents/Resources"), &alias).unwrap();
        assert!(ensure_download_path(&alias.join("new")).is_err());
    }
}
