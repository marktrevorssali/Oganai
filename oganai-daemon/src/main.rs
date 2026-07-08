use std::time::Duration;
use std::thread::sleep;
use std::path::PathBuf;
use anyhow::Result;

fn main() -> Result<()> {
    println!("Oganai daemon starting (simple loop, dry-run)");
    // default scan path: user's home
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let data_dir = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let db = data_dir.join("oganai").join("oganai.db");
    std::fs::create_dir_all(db.parent().unwrap())?;
    loop {
        println!("Daemon: running scan of {}", home.display());
        match oganai_core::scan_to_db(&home, &db) {
            Ok(n) => println!("Daemon: indexed {} files", n),
            Err(e) => eprintln!("Scan error: {}", e),
        }
        // run approved rules in dry-run mode
        match oganai_core::apply_approved_rules(&db, true, 30) {
            Ok(m) => println!("Daemon: rules dry-run reported {} moves", m),
            Err(e) => eprintln!("Rules error: {}", e),
        }
        // sleep for 10 minutes
        sleep(Duration::from_secs(600));
    }
}
