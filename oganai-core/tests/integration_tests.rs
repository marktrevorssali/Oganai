use oganai_core::*;
use rusqlite::Connection;
use std::fs::{self, File};
use tempfile::tempdir;
use std::io::Write;

#[test]
fn test_quarantine_and_undo() {
    let dir = tempdir().unwrap();
    let f = dir.path().join("t.txt");
    let mut file = File::create(&f).unwrap();
    writeln!(file, "hello").unwrap();

    // perform quarantine move
    let qpath = quarantine_move(&f.to_string_lossy(), 1).unwrap();
    assert!(!f.exists());
    assert!(std::path::Path::new(&qpath).exists());

    // find quarantine id
    let items = list_quarantine().unwrap();
    assert!(!items.is_empty());
    let id = items[0].0;

    // undo
    undo_quarantine(id).unwrap();
    assert!(f.exists());
}

#[test]
fn test_persist_duplicates() {
    let dir = tempdir().unwrap();
    let f1 = dir.path().join("a.txt");
    let f2 = dir.path().join("b.txt");
    fs::write(&f1, b"same content").unwrap();
    fs::write(&f2, b"same content").unwrap();
    let db = dir.path().join("scan.db");
    let n = scan_to_db(dir.path(), &db).unwrap();
    assert!(n >= 2);

    let groups = detect_duplicates(&db).unwrap();
    assert!(!groups.is_empty());

    let persisted = persist_duplicates(&db).unwrap();
    assert!(persisted >= 1);

    // verify duplicates table
    let conn = Connection::open(&db).unwrap();
    let cnt: i64 = conn.query_row("SELECT COUNT(*) FROM duplicates", [], |r| r.get(0)).unwrap();
    assert!(cnt >= 2);
}

#[test]
fn test_dormant_files_query() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("scan.db");
    let conn = Connection::open(&db).unwrap();
    init_db(&conn).unwrap();
    // insert two files with old atime
    let old_atime = 1i64; // epoch
    conn.execute("INSERT INTO files (path,size,mtime,atime,partial_hash,full_hash,file_type,scanned_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", rusqlite::params!["/old/file1", 100i64, 1i64, old_atime, "p", "f", "txt", 1i64]).unwrap();
    conn.execute("INSERT INTO files (path,size,mtime,atime,partial_hash,full_hash,file_type,scanned_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", rusqlite::params!["/old/file2", 200i64, 1i64, old_atime, "p", "f", "txt", 1i64]).unwrap();

    let res = dormant_files(&db, 365, 10).unwrap();
    assert!(res.len() >= 2);
}
