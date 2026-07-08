use anyhow::{Context, Result};
use blake3::Hasher;
use rusqlite::{params, Connection};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;
use glob::Pattern;
use serde::{Deserialize, Serialize};
use std::fs;
use std::collections::HashMap;
use sysinfo::System;

pub fn init_db(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "BEGIN;
        CREATE TABLE IF NOT EXISTS files (
            path TEXT PRIMARY KEY,
            size INTEGER,
            mtime INTEGER,
            atime INTEGER,
            partial_hash TEXT,
            full_hash TEXT,
            file_type TEXT,
            scanned_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_size ON files(size);

        CREATE TABLE IF NOT EXISTS duplicates (
            group_id INTEGER,
            path TEXT,
            full_hash TEXT
        );

        CREATE TABLE IF NOT EXISTS rules (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT,
            pattern TEXT,
            target TEXT,
            approved INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS audit_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            timestamp INTEGER,
            action_type TEXT,
            details TEXT,
            reversible_tx TEXT
        );

        CREATE TABLE IF NOT EXISTS quarantine (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            original_path TEXT,
            quarantine_path TEXT,
            moved_at INTEGER,
            retention_until INTEGER
        );

        CREATE TABLE IF NOT EXISTS batches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT,
            created_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS batch_ops (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            batch_id INTEGER,
            original_path TEXT,
            quarantine_path TEXT,
            status TEXT
        );

        COMMIT;",
    )?;
    Ok(())
}

fn ts_from_systemtime(st: SystemTime) -> i64 {
    st.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn compute_partial_and_full_hash(path: &Path) -> Result<(String, String)> {
    let mut f = File::open(path).with_context(|| format!("opening file: {}", path.display()))?;
    // let mut buf: Vec<u8> = Vec::new();
    // Read first 64KiB for partial
    let mut partial = vec![0u8; 64 * 1024];
    let n = f.read(&mut partial).unwrap_or(0);
    partial.truncate(n);
    let mut hasher = Hasher::new();
    hasher.update(&partial);
    let partial_hash = hasher.finalize().to_hex().to_string();

    // Full hash: reset and stream
    f.seek(SeekFrom::Start(0))?;
    let mut hasher_full = Hasher::new();
    let mut buf2 = [0u8; 8 * 1024];
    loop {
        let n = f.read(&mut buf2)?;
        if n == 0 {
            break;
        }
        hasher_full.update(&buf2[..n]);
    }
    let full_hash = hasher_full.finalize().to_hex().to_string();
    Ok((partial_hash, full_hash))
}

pub fn scan_to_db<P: AsRef<Path>>(root: P, db_path: P) -> Result<usize> {
    let root = root.as_ref();
    let db_path = db_path.as_ref();
    let conn = Connection::open(db_path).with_context(|| format!("opening db: {}", db_path.display()))?;
    init_db(&conn)?;
    let mut count = 0usize;
    let scanned_at = ts_from_systemtime(SystemTime::now());

    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_file() {
            // skip obvious folders
            if path.components().any(|c| {
                let s = c.as_os_str().to_string_lossy();
                s == "node_modules" || s == ".git"
            }) {
                continue;
            }
            let meta = match path.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let size = meta.len() as i64;
            let mtime = meta.modified().map(ts_from_systemtime).unwrap_or(0);
            let atime = meta.accessed().map(ts_from_systemtime).unwrap_or(0);
            let file_type = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            let (partial_hash, full_hash) = match compute_partial_and_full_hash(path) {
                Ok(h) => h,
                Err(_) => ("".to_string(), "".to_string()),
            };

            conn.execute(
                "INSERT OR REPLACE INTO files (path,size,mtime,atime,partial_hash,full_hash,file_type,scanned_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![path.to_string_lossy(), size, mtime, atime, partial_hash, full_hash, file_type, scanned_at],
            )?;
            count += 1;
        }
    }

    Ok(count)
}

pub fn detect_duplicates<P: AsRef<Path>>(db_path: P) -> Result<Vec<Vec<String>>> {
    let db_path = db_path.as_ref();
    let conn = Connection::open(db_path).with_context(|| format!("opening db: {}", db_path.display()))?;
    // Fast filter: group by size + partial_hash where more than one
    let mut stmt = conn.prepare(
        "SELECT size, partial_hash FROM files WHERE partial_hash != '' GROUP BY size, partial_hash HAVING COUNT(*) > 1",
    )?;
    let mut rows = stmt.query([])?;
    let mut duplicate_groups: Vec<Vec<String>> = Vec::new();

    while let Some(row) = rows.next()? {
        let size: i64 = row.get(0)?;
        let partial: String = row.get(1)?;
        // fetch candidate files
        let mut q = conn.prepare(
            "SELECT path, full_hash FROM files WHERE size = ?1 AND partial_hash = ?2",
        )?;
        let mut qrows = q.query(params![size, partial])?;
        use std::collections::HashMap;
        let mut by_full: HashMap<String, Vec<String>> = HashMap::new();
        while let Some(r2) = qrows.next()? {
            let path: String = r2.get(0)?;
            let full: String = r2.get(1)?;
            by_full.entry(full).or_default().push(path);
        }

        for (_full, paths) in by_full.into_iter() {
            if paths.len() > 1 {
                duplicate_groups.push(paths);
            }
        }
    }

    Ok(duplicate_groups)
}

pub fn persist_duplicates<P: AsRef<Path>>(db_path: P) -> Result<usize> {
    let groups = detect_duplicates(&db_path)?;
    let conn = Connection::open(db_path.as_ref())?;
    let mut gid = 1i64;
    for g in groups.iter() {
        for p in g.iter() {
            // fetch full_hash
            let full: String = conn
                .query_row("SELECT full_hash FROM files WHERE path = ?1", params![p], |r| r.get(0))
                .unwrap_or_else(|_| "".to_string());
            conn.execute("INSERT INTO duplicates (group_id, path, full_hash) VALUES (?1,?2,?3)", params![gid, p, full])?;
        }
        gid += 1;
    }
    Ok((gid - 1) as usize)
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Rule {
    pub id: Option<i64>,
    pub name: String,
    pub pattern: String,
    pub target: String,
    pub approved: bool,
}

pub fn add_rule<P: AsRef<Path>>(db_path: P, rule: &Rule) -> Result<i64> {
    let conn = Connection::open(db_path.as_ref())?;
    conn.execute(
        "INSERT INTO rules (name,pattern,target,approved) VALUES (?1,?2,?3,?4)",
        params![rule.name, rule.pattern, rule.target, if rule.approved { 1 } else { 0 }],
    )?;
    let id = conn.last_insert_rowid();
    Ok(id)
}

pub fn list_rules<P: AsRef<Path>>(db_path: P) -> Result<Vec<Rule>> {
    let conn = Connection::open(db_path.as_ref())?;
    let mut stmt = conn.prepare("SELECT id,name,pattern,target,approved FROM rules")?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(Rule {
            id: Some(r.get(0)?),
            name: r.get(1)?,
            pattern: r.get(2)?,
            target: r.get(3)?,
            approved: r.get::<_, i64>(4)? != 0,
        });
    }
    Ok(out)
}

pub fn propose_moves<P: AsRef<Path>>(db_path: P) -> Result<HashMap<String, Vec<String>>> {
    let conn = Connection::open(db_path.as_ref())?;
    let rules = list_rules(db_path.as_ref())?;
    let mut proposals: HashMap<String, Vec<String>> = HashMap::new();
    for r in rules.iter() {
        let pat = r.pattern.as_str();
        let pattern = Pattern::new(pat).with_context(|| format!("invalid glob pattern: {}", pat))?;
        let mut stmt = conn.prepare("SELECT path FROM files")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            if let Some(fname) = Path::new(&path).file_name().and_then(|s| s.to_str()) {
                if pattern.matches(fname) {
                    proposals.entry(r.name.clone()).or_default().push(path.clone());
                }
            }
        }
    }
    Ok(proposals)
}

fn oganai_data_dir() -> Result<std::path::PathBuf> {
    let mut dir = dirs::data_local_dir().ok_or_else(|| anyhow::anyhow!("cannot locate local data dir"))?;
    dir.push("oganai");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn quarantine_move(original: &str, retention_days: i64) -> Result<String> {
    let qdir = oganai_data_dir()?.join("quarantine");
    fs::create_dir_all(&qdir)?;
    let file_name = Path::new(original)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid path"))?;
    let timestamp = ts_from_systemtime(SystemTime::now());
    let quarantine_name = format!("{}_{}", timestamp, file_name);
    let qpath = qdir.join(&quarantine_name);
    fs::rename(original, &qpath)?;
    // record in DB
    let db = oganai_data_dir()?.join("oganai.db");
    let conn = Connection::open(&db)?;
    let retention_until = timestamp + retention_days * 24 * 3600;
    conn.execute(
        "INSERT INTO quarantine (original_path, quarantine_path, moved_at, retention_until) VALUES (?1,?2,?3,?4)",
        params![original, qpath.to_string_lossy(), timestamp, retention_until],
    )?;
    // audit log
    conn.execute(
        "INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)",
        params![timestamp, "quarantine_move", format!("{} -> {}", original, qpath.to_string_lossy()), original],
    )?;
    Ok(qpath.to_string_lossy().to_string())
}

pub fn list_quarantine() -> Result<Vec<(i64, String, String, i64)>> {
    let db = oganai_data_dir()?.join("oganai.db");
    let conn = Connection::open(&db)?;
    let mut stmt = conn.prepare("SELECT id, original_path, quarantine_path, retention_until FROM quarantine")?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
    }
    Ok(out)
}

pub fn undo_quarantine(id: i64) -> Result<()> {
    let db = oganai_data_dir()?.join("oganai.db");
    let conn = Connection::open(&db)?;
    let row: (String, String) = conn.query_row("SELECT original_path, quarantine_path FROM quarantine WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (original, qpath) = row;
    fs::rename(&qpath, &original)?;
    conn.execute("DELETE FROM quarantine WHERE id = ?1", params![id])?;
    let timestamp = ts_from_systemtime(SystemTime::now());
    conn.execute(
        "INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)",
        params![timestamp, "undo_quarantine", format!("{} <- {}", original, qpath), original],
    )?;
    Ok(())
}

pub fn apply_approved_rules<P: AsRef<Path>>(db_path: P, dry_run: bool, _retention_days: i64) -> Result<usize> {
    let conn = Connection::open(db_path.as_ref())?;
    let mut stmt = conn.prepare("SELECT id,name,pattern,target FROM rules WHERE approved = 1")?;
    let mut rows = stmt.query([])?;
    let mut moved = 0usize;
    while let Some(r) = rows.next()? {
        let _id: i64 = r.get(0)?;
        let name: String = r.get(1)?;
        let pattern: String = r.get(2)?;
        let target: String = r.get(3)?;
        let patt = Pattern::new(&pattern)?;
        let mut fstmt = conn.prepare("SELECT path FROM files")?;
        let mut frows = fstmt.query([])?;
        while let Some(f) = frows.next()? {
            let path: String = f.get(0)?;
            if let Some(fname) = Path::new(&path).file_name().and_then(|s| s.to_str()) {
                if patt.matches(fname) {
                    if dry_run {
                        // only report
                        println!("[dry-run] rule '{}' would move {} -> {}", name, path, target);
                    } else {
                        // move into target directory, creating it
                        fs::create_dir_all(&target)?;
                        let dest = Path::new(&target).join(Path::new(&path).file_name().unwrap());
                        fs::rename(&path, &dest)?;
                        // record in audit and possibly quarantine
                        let timestamp = ts_from_systemtime(SystemTime::now());
                        conn.execute(
                            "INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)",
                            params![timestamp, "rule_move", format!("{} -> {}", path, dest.to_string_lossy()), path],
                        )?;
                        moved += 1;
                    }
                }
            }
        }
    }
    Ok(moved)
}

pub fn cpu_memory_snapshot() -> Result<(f32, u64)> {
    let mut sys = System::new_all();
    // sys.refresh_cpu();
    sys.refresh_all();
    sys.refresh_memory();
    let cpu = sys.global_cpu_usage();
    let used = sys.used_memory();
    Ok((cpu, used))
}

pub fn perform_quarantine_batch<P: AsRef<Path>>(db_path: P, paths: &[String], retention_days: i64, simulate_crash_after: Option<usize>) -> Result<i64> {
    let db_path = db_path.as_ref();
    let conn = Connection::open(db_path)?;
    let timestamp = ts_from_systemtime(SystemTime::now());
    conn.execute("INSERT INTO batches (name, created_at) VALUES (?1,?2)", params![format!("batch_{}", timestamp), timestamp])?;
    let batch_id = conn.last_insert_rowid();
    // insert ops as pending
    for p in paths.iter() {
        conn.execute("INSERT INTO batch_ops (batch_id, original_path, quarantine_path, status) VALUES (?1,?2,?3,?4)", params![batch_id, p, "", "pending"])?;
    }

    let qdir = oganai_data_dir()?.join("quarantine");
    fs::create_dir_all(&qdir)?;

    for (i, p) in paths.iter().enumerate() {
        // compute target
        let file_name = Path::new(p).file_name().and_then(|s| s.to_str()).ok_or_else(|| anyhow::anyhow!("invalid path"))?;
        let quarantine_name = format!("{}_{}", timestamp, file_name);
        let qpath = qdir.join(&quarantine_name);
        // perform move
        fs::rename(p, &qpath)?;
        // update batch_op
        conn.execute("UPDATE batch_ops SET quarantine_path = ?1, status = ?2 WHERE batch_id = ?3 AND original_path = ?4", params![qpath.to_string_lossy(), "done", batch_id, p])?;
        // record in quarantine and audit
        let retention_until = timestamp + retention_days * 24 * 3600;
        conn.execute("INSERT INTO quarantine (original_path, quarantine_path, moved_at, retention_until) VALUES (?1,?2,?3,?4)", params![p, qpath.to_string_lossy(), timestamp, retention_until])?;
        conn.execute("INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)", params![timestamp, "quarantine_move", format!("{} -> {}", p, qpath.to_string_lossy()), p])?;

        if let Some(limit) = simulate_crash_after {
            if i + 1 == limit {
                return Err(anyhow::anyhow!("simulated crash"));
            }
        }
    }

    Ok(batch_id)
}

pub fn recover_batches<P: AsRef<Path>>(db_path: P) -> Result<usize> {
    let db_path = db_path.as_ref();
    let conn = Connection::open(db_path)?;
    let mut stmt = conn.prepare("SELECT id, original_path, quarantine_path, status FROM batch_ops WHERE status != 'done'")?;
    let mut rows = stmt.query([])?;
    let mut completed = 0usize;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let orig: String = r.get(1)?;
        let _qpath: String = r.get(2)?;
        // if file still at original path, move it to quarantine
        if Path::new(&orig).exists() {
            let qdir = oganai_data_dir()?.join("quarantine");
            fs::create_dir_all(&qdir)?;
            let file_name = Path::new(&orig).file_name().and_then(|s| s.to_str()).ok_or_else(|| anyhow::anyhow!("invalid path"))?;
            let timestamp = ts_from_systemtime(SystemTime::now());
            let quarantine_name = format!("{}_{}", timestamp, file_name);
            let new_q = qdir.join(&quarantine_name);
            fs::rename(&orig, &new_q)?;
            conn.execute("UPDATE batch_ops SET quarantine_path = ?1, status = 'done' WHERE id = ?2", params![new_q.to_string_lossy(), id])?;
            conn.execute("INSERT INTO quarantine (original_path, quarantine_path, moved_at, retention_until) VALUES (?1,?2,?3,?4)", params![orig, new_q.to_string_lossy(), timestamp, timestamp + 30 * 24 * 3600])?;
            conn.execute("INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)", params![timestamp, "quarantine_recover", format!("{} -> {}", orig, new_q.to_string_lossy()), orig])?;
            completed += 1;
        } else {
            // original missing, maybe already moved; mark done
            conn.execute("UPDATE batch_ops SET status = 'done' WHERE id = ?1", params![id])?;
        }
    }
    Ok(completed)
}

pub fn compress_files(paths: &[String], archive_path: &str) -> Result<()> {
    use std::io::Write;
    let file = File::create(archive_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let options: zip::write::FileOptions<()> = zip::write::FileOptions::default()
    .compression_method(zip::CompressionMethod::Deflated);
    for p in paths.iter() {
        let fname = Path::new(p)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| anyhow::anyhow!("invalid path"))?;
        zip.start_file(fname, options.clone())?;
        let mut f = File::open(p)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        zip.write_all(&buf)?;
    }
    zip.finish()?;
    // compute archive hash
    let mut af = File::open(archive_path)?;
    let mut hasher = Hasher::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = af.read(&mut buf)?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    let archive_hash = hasher.finalize().to_hex().to_string();
    let timestamp = ts_from_systemtime(SystemTime::now());
    let db = oganai_data_dir()?.join("oganai.db");
    let conn = Connection::open(&db)?;
    conn.execute(
        "INSERT INTO audit_log (timestamp, action_type, details, reversible_tx) VALUES (?1,?2,?3,?4)",
        params![timestamp, "compress", format!("archive={} hash={}", archive_path, archive_hash), ""],
    )?;
    Ok(())
}

pub fn dormant_files<P: AsRef<Path>>(db_path: P, days: i64, limit: usize) -> Result<Vec<(String, i64)>> {
    let conn = Connection::open(db_path.as_ref())?;
    let cutoff = ts_from_systemtime(SystemTime::now()) - days * 24 * 3600;
    let mut stmt = conn.prepare("SELECT path, size FROM files WHERE atime < ?1 ORDER BY size DESC LIMIT ?2")?;
    let mut rows = stmt.query(params![cutoff, limit as i64])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push((r.get(0)?, r.get(1)?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use std::fs::write;

    #[test]
    fn smoke_scan() {
        let dir = tempdir().unwrap();
        let f1 = dir.path().join("a.txt");
        write(&f1, b"hello").unwrap();
        let db = dir.path().join("scan.db");
        let n = scan_to_db(dir.path(), &db).unwrap();
        assert!(n >= 1);
    }
}
