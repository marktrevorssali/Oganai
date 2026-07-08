use oganai_core::*;
use std::fs::{self, File};
use tempfile::tempdir;
use std::io::Write;

#[test]
fn batch_quarantine_recovery() {
    let dir = tempdir().unwrap();
    // create 5 files
    let mut paths = Vec::new();
    for i in 0..5 {
        let p = dir.path().join(format!("f{}.txt", i));
        let mut f = File::create(&p).unwrap();
        writeln!(f, "data {}", i).unwrap();
        paths.push(p.to_string_lossy().to_string());
    }

    let db = dir.path().join("scan.db");
    // initialize DB
    let conn = rusqlite::Connection::open(&db).unwrap();
    init_db(&conn).unwrap();

    // perform batch with simulated crash after 2 moves
    let res = perform_quarantine_batch(&db, &paths, 30, Some(2));
    assert!(res.is_err());

    // verify some files moved, some remain
    let mut moved = 0;
    let mut remain = 0;
    for p in paths.iter() {
        if std::path::Path::new(p).exists() { remain += 1; } else { moved += 1; }
    }
    assert_eq!(moved, 2);
    assert_eq!(remain, 3);

    // recover pending ops
    let completed = recover_batches(&db).unwrap();
    // should have completed the remaining moves
    assert!(completed >= 1);

    // now all original paths should be absent
    for p in paths.iter() {
        assert!(!std::path::Path::new(p).exists());
    }
}
