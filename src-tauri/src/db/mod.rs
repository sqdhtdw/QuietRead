pub mod ai_repo;
pub mod books_repo;
pub mod chapters_repo;
pub mod migrations;
pub mod purify_repo;
pub mod reader_repo;
pub mod settings_repo;
pub mod tags_repo;

use crate::error::{AppError, AppResult};
use crate::models::{now_millis, BackupSummary};
use crate::system::startup_log;
use rusqlite::{Connection, OpenFlags, Transaction};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// 线程安全的 SQLite 连接管理器（WAL + busy_timeout + 读写连接分离）
pub struct DbManager {
    db_path: PathBuf,
    write_conn: Mutex<Option<Connection>>,
    read_conn: Mutex<Option<Connection>>,
}

impl DbManager {
    pub fn open(db_path: PathBuf) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut writer = Self::open_rw_connection(&db_path)?;
        migrations::run_migrations(&mut writer)?;
        let reader = Self::open_ro_connection(&db_path)?;

        Ok(Self {
            db_path,
            write_conn: Mutex::new(Some(writer)),
            read_conn: Mutex::new(Some(reader)),
        })
    }

    fn open_rw_connection(path: &Path) -> AppResult<Connection> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        if let Err(err) = conn.execute_batch("PRAGMA journal_mode = WAL;") {
            startup_log::log_warn(
                "db.journal_mode",
                &format!("启用 SQLite WAL 模式失败，已回退 DELETE 模式：{err}"),
            );
            conn.execute_batch("PRAGMA journal_mode = DELETE;")?;
        }
        conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
        Ok(conn)
    }

    fn open_ro_connection(path: &Path) -> AppResult<Connection> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
        Ok(conn)
    }

    /// 耗时只读任务（如全文检索）使用独立只读连接，充分利用 WAL 并发读写不阻塞 UI
    pub fn open_detached_readonly(&self) -> AppResult<Connection> {
        Self::open_ro_connection(&self.db_path)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn with_write<T, F>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T>,
    {
        let mut guard = self
            .write_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库写锁状态异常".to_string()))?;
        let conn = guard
            .as_mut()
            .ok_or_else(|| AppError::Internal("数据库写连接未就绪".to_string()))?;
        f(conn)
    }

    pub fn with_transaction<T, F>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&Transaction<'_>) -> AppResult<T>,
    {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let result = f(&tx)?;
            tx.commit()?;
            Ok(result)
        })
    }

    pub fn with_read<T, F>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&Connection) -> AppResult<T>,
    {
        let mut guard = self
            .read_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库读锁状态异常".to_string()))?;
        let conn = guard
            .as_mut()
            .ok_or_else(|| AppError::Internal("数据库读连接未就绪".to_string()))?;
        f(conn)
    }

    /// 导出一致性数据库备份：先执行 PRAGMA wal_checkpoint(TRUNCATE)，再原子写入目标路径
    pub fn export_backup(&self, dest_path: &Path) -> AppResult<BackupSummary> {
        if dest_path.as_os_str().is_empty() {
            return Err(AppError::InvalidArgument("导出路径不能为空".to_string()));
        }
        if dest_path == self.db_path {
            return Err(AppError::InvalidArgument(
                "导出路径不能与当前数据库文件相同".to_string(),
            ));
        }
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        // 固定锁序：先写锁再读锁，防止 checkpoint 期间有长读阻挡截断
        let write_guard = self
            .write_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库写锁状态异常".to_string()))?;
        let _read_guard = self
            .read_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库读锁状态异常".to_string()))?;

        let conn = write_guard
            .as_ref()
            .ok_or_else(|| AppError::Internal("数据库写连接未就绪".to_string()))?;

        let (busy, _log, _checkpointed): (i64, i64, i64) =
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE);", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
        if busy != 0 {
            return Err(AppError::BackupInvalid(
                "数据库正在被其他只读任务占用，请稍后重试导出".to_string(),
            ));
        }

        let tmp_path = temp_sibling_path(dest_path, "tmp");
        if let Err(err) = fs::copy(&self.db_path, &tmp_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        if let Err(err) = sanitize_backup_file(&tmp_path) {
            let _ = fs::remove_file(&tmp_path);
            let _ = fs::remove_file(sidecar_path(&tmp_path, "-wal"));
            let _ = fs::remove_file(sidecar_path(&tmp_path, "-shm"));
            return Err(err);
        }
        replace_file(&tmp_path, dest_path)?;

        let size_bytes = fs::metadata(dest_path)?.len();
        collect_backup_summary(conn, dest_path, size_bytes)
    }

    /// 写入或覆盖本地滚动备份（先清理并 VACUUM INTO 临时文件，再原子替换目标文件）
    pub fn write_rolling_backup(&self, dest_path: &Path) -> AppResult<()> {
        if dest_path.as_os_str().is_empty() {
            return Err(AppError::InvalidArgument("备份路径不能为空".to_string()));
        }
        if dest_path == self.db_path {
            return Err(AppError::InvalidArgument(
                "备份路径不能与当前数据库文件相同".to_string(),
            ));
        }
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let tmp_path = sidecar_path(dest_path, ".tmp");
        let tmp_str = tmp_path
            .to_str()
            .ok_or_else(|| AppError::InvalidArgument("备份临时路径编码无效".to_string()))?
            .to_string();

        self.with_write(|conn| {
            // VACUUM INTO 在目标文件已存在时会报错，必须先清理残留临时文件
            if tmp_path.exists() {
                let _ = fs::remove_file(&tmp_path);
            }
            if let Err(err) = conn.execute("VACUUM INTO ?1;", rusqlite::params![tmp_str]) {
                let _ = fs::remove_file(&tmp_path);
                return Err(err.into());
            }
            if let Err(err) = replace_file(&tmp_path, dest_path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(err.into());
            }
            Ok(())
        })
    }

    /// 校验并导入备份数据库，失败时自动从 .bak 回滚
    pub fn import_backup(&self, src_path: &Path) -> AppResult<BackupSummary> {
        if !src_path.is_file() {
            return Err(AppError::NotFound("指定的备份文件不存在".to_string()));
        }
        if src_path == self.db_path {
            return Err(AppError::InvalidArgument(
                "不能从当前运行中的数据库文件导入".to_string(),
            ));
        }

        validate_backup_file(src_path)?;

        let mut write_guard = self
            .write_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库写锁状态异常".to_string()))?;
        let mut read_guard = self
            .read_conn
            .lock()
            .map_err(|_| AppError::Internal("数据库读锁状态异常".to_string()))?;

        if let Some(conn) = write_guard.as_ref() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }

        // 先释放连接句柄，避免 Windows 文件锁阻碍替换
        drop(read_guard.take());
        drop(write_guard.take());

        let bak_path = temp_sibling_path(&self.db_path, "bak");
        let wal_path = sidecar_path(&self.db_path, "-wal");
        let shm_path = sidecar_path(&self.db_path, "-shm");

        if self.db_path.exists() {
            fs::copy(&self.db_path, &bak_path)?;
        }
        let _ = fs::remove_file(&wal_path);
        let _ = fs::remove_file(&shm_path);

        let restore_result: AppResult<BackupSummary> = (|| {
            let tmp_path = temp_sibling_path(&self.db_path, "restore");
            fs::copy(src_path, &tmp_path)?;
            replace_file(&tmp_path, &self.db_path)?;

            let mut new_writer = Self::open_rw_connection(&self.db_path)?;
            migrations::run_migrations(&mut new_writer)?;
            let new_reader = Self::open_ro_connection(&self.db_path)?;

            let size_bytes = fs::metadata(src_path)?.len();
            let summary = collect_backup_summary(&new_writer, src_path, size_bytes)?;
            *write_guard = Some(new_writer);
            *read_guard = Some(new_reader);
            Ok(summary)
        })();

        match restore_result {
            Ok(summary) => {
                let _ = fs::remove_file(&bak_path);
                Ok(summary)
            }
            Err(err) => {
                let _ = fs::remove_file(&wal_path);
                let _ = fs::remove_file(&shm_path);
                if bak_path.exists() {
                    let _ = replace_file(&bak_path, &self.db_path);
                }
                if let Ok(writer) = Self::open_rw_connection(&self.db_path) {
                    *write_guard = Some(writer);
                }
                if let Ok(reader) = Self::open_ro_connection(&self.db_path) {
                    *read_guard = Some(reader);
                }
                Err(AppError::BackupInvalid(format!(
                    "恢复备份失败，已自动回滚至原数据：{err}"
                )))
            }
        }
    }
}

fn validate_backup_file(path: &Path) -> AppResult<()> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 16];
    let read_len = file.read(&mut header)?;
    if read_len < 16 || &header != SQLITE_MAGIC {
        return Err(AppError::BackupInvalid(
            "文件不是有效的 SQLite 数据库备份".to_string(),
        ));
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)
        .map_err(|e| AppError::BackupInvalid(format!("无法读取备份数据库：{e}")))?;

    let check: String = conn
        .query_row("PRAGMA quick_check;", [], |row| row.get(0))
        .map_err(|e| AppError::BackupInvalid(format!("备份完整性校验失败：{e}")))?;
    if !check.eq_ignore_ascii_case("ok") {
        return Err(AppError::BackupInvalid(format!(
            "备份数据库已损坏：{check}"
        )));
    }

    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table';")?;
    let existing: HashSet<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .filter_map(Result::ok)
        .collect();

    for required in migrations::REQUIRED_TABLES {
        if !existing.contains(*required) {
            return Err(AppError::BackupInvalid(format!(
                "备份缺少核心数据表：{required}"
            )));
        }
    }

    Ok(())
}

fn collect_backup_summary(
    conn: &Connection,
    path: &Path,
    size_bytes: u64,
) -> AppResult<BackupSummary> {
    let book_count: i64 = conn.query_row("SELECT COUNT(1) FROM books;", [], |r| r.get(0))?;
    let bookmark_count: i64 =
        conn.query_row("SELECT COUNT(1) FROM bookmarks;", [], |r| r.get(0))?;
    let tag_count: i64 = conn.query_row("SELECT COUNT(1) FROM tags;", [], |r| r.get(0))?;
    let rule_count: i64 =
        conn.query_row("SELECT COUNT(1) FROM purify_rules;", [], |r| r.get(0))?;

    Ok(BackupSummary {
        path: path.to_string_lossy().to_string(),
        size_bytes,
        book_count,
        bookmark_count,
        tag_count,
        rule_count,
        exported_or_restored_at: now_millis(),
    })
}

fn sanitize_backup_file(path: &Path) -> AppResult<()> {
    {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        // 移除外部下载器、OPDS 书库、自定义 TTS、AI 助手与 WebDAV 凭据，并通过 VACUUM 重写空闲页杜绝原始字节残留
        conn.execute_batch(
            "PRAGMA journal_mode = DELETE;
             DELETE FROM app_settings WHERE key IN ('tomatoPassword', 'opdsPassword', 'ttsCustomKey', 'aiApiKey', 'webdavPassword');
             VACUUM;",
        )?;
    }
    let _ = fs::remove_file(sidecar_path(path, "-wal"));
    let _ = fs::remove_file(sidecar_path(path, "-shm"));
    let _ = fs::remove_file(sidecar_path(path, "-journal"));
    Ok(())
}

/// 在当前连接或事务内写入同步删除墓碑（用于阻止跨设备同步复活已删条目）
pub fn record_sync_tombstone(
    conn: &Connection,
    entity_type: &str,
    entity_id: &str,
    deleted_at: i64,
) -> AppResult<()> {
    let trimmed = entity_id.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(entity_type, entity_id) DO UPDATE SET
             deleted_at = MAX(deleted_at, excluded.deleted_at);",
        rusqlite::params![entity_type, trimmed, deleted_at],
    )?;
    Ok(())
}

fn sidecar_path(base: &Path, suffix: &str) -> PathBuf {
    let mut os = base.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn temp_sibling_path(target: &Path, ext: &str) -> PathBuf {
    let stamp = now_millis();
    let mut os = target.as_os_str().to_os_string();
    os.push(format!(".{stamp}.{ext}"));
    PathBuf::from(os)
}

pub fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) if to.exists() => {
            fs::remove_file(to)?;
            fs::rename(from, to)
        }
        Err(err) => Err(err),
    }
}
