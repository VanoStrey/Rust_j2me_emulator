use j2me_core::classfile::{ClassFile, ConstantPoolEntry};
use j2me_core::jar::jar_loader::JarArchive;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Serialize)]
pub struct ApiUsageEntry {
    pub signature: String,
    pub jar_count: usize,
}

#[derive(Debug, Serialize)]
pub struct ApiScanReport {
    pub total_jars: usize,
    pub parsed_jars: usize,
    pub parse_errors: usize,
    pub unique_apis: usize,
    pub elapsed_secs: f64,
    pub apis: Vec<ApiUsageEntry>,
}

fn is_external_api_class(cls: &str) -> bool {
    cls.starts_with("java/")
        || cls.starts_with("javax/")
        || cls.starts_with("com/nokia/")
        || cls.starts_with("com/mascotcapsule/")
        || cls.starts_with("com/samsung/")
        || cls.starts_with("com/siemens/")
        || cls.starts_with("com/sprintpcs/")
        || cls.starts_with("com/sonyericsson/")
        || cls.starts_with("com/motorola/")
        || cls.starts_with("com/vodafone/")
        || cls.starts_with("org/w3c/")
        || cls.starts_with("org/xml/")
}

fn collect_jars_recursive(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && recursive {
                collect_jars_recursive(&path, recursive, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("jar") {
                out.push(path);
            }
        }
    }
}

pub fn run_scan_apis(
    dir: &str,
    recursive: bool,
    jobs: usize,
    out_json: Option<&str>,
) -> Result<(), String> {
    let start = Instant::now();
    let mut jars = Vec::new();
    collect_jars_recursive(Path::new(dir), recursive, &mut jars);
    jars.sort();

    if jars.is_empty() {
        return Err(format!("No .jar files found in {}", dir));
    }

    let total_jars = jars.len();
    let num_jobs = jobs.max(1).min(total_jars);
    println!(
        " [SCAN-APIS] Scanning {} JAR(s) using {} worker thread(s)...",
        total_jars, num_jobs
    );

    let next_idx = AtomicUsize::new(0);
    let parsed_jars = AtomicUsize::new(0);
    let parse_errors = AtomicUsize::new(0);
    let api_counts: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

    std::thread::scope(|s| {
        for _ in 0..num_jobs {
            s.spawn(|| {
                let mut local_counts: BTreeMap<String, usize> = BTreeMap::new();
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= total_jars {
                        break;
                    }
                    let jar_path = &jars[idx];
                    let Ok(bytes) = fs::read(jar_path) else {
                        parse_errors.fetch_add(1, Ordering::Relaxed);
                        continue;
                    };
                    let Ok(jar) = JarArchive::parse(&bytes) else {
                        parse_errors.fetch_add(1, Ordering::Relaxed);
                        continue;
                    };
                    parsed_jars.fetch_add(1, Ordering::Relaxed);

                    let mut guest_classes: HashSet<String> = HashSet::new();
                    for name in jar.entries.keys() {
                        if let Some(cls) = name.strip_suffix(".class") {
                            guest_classes.insert(cls.to_string());
                        }
                    }

                    let mut jar_apis: HashSet<String> = HashSet::new();
                    for (name, data) in &jar.entries {
                        if !name.ends_with(".class") {
                            continue;
                        }
                        if let Ok(cf) = ClassFile::parse(data) {
                            for (cp_idx, entry) in cf.constant_pool.entries.iter().enumerate() {
                                if matches!(
                                    entry,
                                    ConstantPoolEntry::MethodRef { .. }
                                        | ConstantPoolEntry::InterfaceMethodRef { .. }
                                ) {
                                    if let Some((cls, method, desc)) =
                                        cf.constant_pool.get_method_ref(cp_idx as u16)
                                    {
                                        if is_external_api_class(cls)
                                            && !guest_classes.contains(cls)
                                        {
                                            jar_apis.insert(format!("{}.{}{}", cls, method, desc));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    for api in jar_apis {
                        *local_counts.entry(api).or_insert(0) += 1;
                    }
                }

                let mut global = api_counts.lock().unwrap();
                for (k, v) in local_counts {
                    *global.entry(k).or_insert(0) += v;
                }
            });
        }
    });

    let global_counts = api_counts.into_inner().unwrap();
    let mut apis: Vec<ApiUsageEntry> = global_counts
        .into_iter()
        .map(|(signature, jar_count)| ApiUsageEntry {
            signature,
            jar_count,
        })
        .collect();
    apis.sort_by(|a, b| {
        b.jar_count
            .cmp(&a.jar_count)
            .then_with(|| a.signature.cmp(&b.signature))
    });

    let elapsed_secs = start.elapsed().as_secs_f64();
    let parsed = parsed_jars.load(Ordering::Relaxed);
    let errs = parse_errors.load(Ordering::Relaxed);

    println!(
        " [SCAN-APIS] Done in {:.2}s | parsed={}/{} (errors={}) | unique external APIs={}",
        elapsed_secs,
        parsed,
        total_jars,
        errs,
        apis.len()
    );
    println!(" [TOP 30 EXTERNAL APIS]");
    for entry in apis.iter().take(30) {
        println!("   [{:4} JARs] {}", entry.jar_count, entry.signature);
    }

    if let Some(out_path) = out_json {
        let report = ApiScanReport {
            total_jars,
            parsed_jars: parsed,
            parse_errors: errs,
            unique_apis: apis.len(),
            elapsed_secs,
            apis,
        };
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("Failed to serialize API scan report: {}", e))?;
        fs::write(out_path, json)
            .map_err(|e| format!("Failed to write {}: {}", out_path, e))?;
        println!(" [SCAN-APIS] Wrote full report to {}", out_path);
    }

    Ok(())
}
