use anyhow::Result;
use std::env;
use std::path::PathBuf;

fn print_usage() {
    eprintln!("Usage:");
    eprintln!("  oganai-cli scan <path-to-scan> <db-path>");
    eprintln!("  oganai-cli dedup <db-path>");
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return Ok(());
    }
    match args[1].as_str() {
        "scan" => {
            if args.len() < 4 {
                print_usage();
                return Ok(());
            }
            let root = PathBuf::from(&args[2]);
            let db = PathBuf::from(&args[3]);
            println!("Scanning {} -> {}", root.display(), db.display());
            let n = oganai_core::scan_to_db(root, db)?;
            println!("Indexed {} files.", n);
        }
        "dedup" => {
            if args.len() < 4 {
                print_usage();
                return Ok(());
            }
            match args[2].as_str() {
                "list" => {
                    let db = PathBuf::from(&args[3]);
                    let groups = oganai_core::detect_duplicates(db)?;
                    if groups.is_empty() {
                        println!("No duplicates found.");
                    } else {
                        println!("Found {} duplicate groups:", groups.len());
                        for (i, g) in groups.iter().enumerate() {
                            println!("Group {}:", i + 1);
                            for p in g {
                                println!("  - {}", p);
                            }
                        }
                    }
                }
                "persist" => {
                    if args.len() < 4 {
                        print_usage();
                        return Ok(());
                    }
                    let db = PathBuf::from(&args[3]);
                    let n = oganai_core::persist_duplicates(db)?;
                    println!("Persisted {} duplicate groups.", n);
                }
                _ => print_usage(),
            }
        }
        "rules" => {
            if args.len() < 3 {
                print_usage();
                return Ok(());
            }
            match args[2].as_str() {
                "add" => {
                    if args.len() < 7 {
                        eprintln!("Usage: oganai-cli rules add <db-path> <name> <pattern> <target> [--approve]");
                        return Ok(());
                    }
                    let db = PathBuf::from(&args[3]);
                    let name = args[4].clone();
                    let pattern = args[5].clone();
                    let target = args[6].clone();
                    let approve = args.iter().any(|s| s == "--approve");
                    let rule = oganai_core::Rule { id: None, name, pattern, target, approved: approve };
                    let id = oganai_core::add_rule(db, &rule)?;
                    println!("Added rule id={}", id);
                }
                "list" => {
                    if args.len() < 4 { print_usage(); return Ok(()); }
                    let db = PathBuf::from(&args[3]);
                    let rules = oganai_core::list_rules(db)?;
                    for r in rules { println!("{:?}", r); }
                }
                "propose" => {
                    if args.len() < 4 { print_usage(); return Ok(()); }
                    let db = PathBuf::from(&args[3]);
                    let proposals = oganai_core::propose_moves(db)?;
                    for (rule, paths) in proposals {
                        println!("Rule: {} -> {} files", rule, paths.len());
                    }
                }
                "apply" => {
                    if args.len() < 5 { print_usage(); return Ok(()); }
                    let db = PathBuf::from(&args[3]);
                    let dry = args[4].as_str() == "--dry" || args.iter().any(|s| s == "--dry");
                    let moved = oganai_core::apply_approved_rules(db, dry, 30)?;
                    println!("Moved {} files.", moved);
                }
                _ => print_usage(),
            }
        }
        "quarantine" => {
            if args.len() < 3 { print_usage(); return Ok(()); }
            match args[2].as_str() {
                "list" => {
                    let items = oganai_core::list_quarantine()?;
                    if items.is_empty() { println!("No quarantine items."); }
                    for (id, orig, _qpath, until) in items {
                        println!("{}: {} -> {} (retain until {})", id, orig, _qpath, until);
                    }
                }
                "undo" => {
                    if args.len() < 4 { eprintln!("Usage: oganai-cli quarantine undo <id>"); return Ok(()); }
                    let id: i64 = args[3].parse().unwrap_or(0);
                    oganai_core::undo_quarantine(id)?;
                    println!("Restored quarantine id={}", id);
                }
                _ => print_usage(),
            }
        }
        "monitor" => {
            let (cpu, mem) = oganai_core::cpu_memory_snapshot()?;
            println!("CPU: {:.2}%  Mem used: {} KB", cpu, mem);
        }
        "compress" => {
            if args.len() < 4 { eprintln!("Usage: oganai-cli compress <archive.zip> <file1> [file2 ...]"); return Ok(()); }
            let archive = &args[2];
            let files: Vec<String> = args[3..].to_vec();
            oganai_core::compress_files(&files, archive)?;
            println!("Wrote archive {}", archive);
        }
        "dormant" => {
            if args.len() < 4 { eprintln!("Usage: oganai-cli dormant <db-path> <days> [limit]"); return Ok(()); }
            let db = PathBuf::from(&args[2]);
            let days: i64 = args[3].parse().unwrap_or(180);
            let limit: usize = if args.len() >= 5 { args[4].parse().unwrap_or(50) } else { 50 };
            let items = oganai_core::dormant_files(db, days, limit)?;
            for (p, s) in items { println!("{}  {} bytes", p, s); }
        }
        _ => print_usage(),
    }
    Ok(())
}
