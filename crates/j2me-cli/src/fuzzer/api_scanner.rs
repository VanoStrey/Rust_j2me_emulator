use crate::fuzzer::clustering::normalize_game_title;
use crate::util::sha256_hex as sha256_digest;
use j2me_core::classfile::{ClassFile, ConstantPoolEntry};
use j2me_core::jar::jar_loader::JarArchive;
use j2me_core::jar::resolution_detector::ResolutionDetector;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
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
pub struct RomFingerprint {
    pub jar_sha256: String,
    pub jar_path: String,
    pub normalized_title: String,
    pub cldc_profile: Option<String>,
    pub midp_profile: Option<String>,
    pub detected_resolution: String,
    pub resolution_source: String,
    pub vendor_apis: Vec<String>,
    pub audio_formats: Vec<String>,
    pub image_formats: Vec<String>,
    pub uses_m3g: bool,
    pub uses_mascot: bool,
    pub uses_rms: bool,
    pub required_classes: Vec<String>,
    pub required_methods: Vec<String>,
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
        || cls.starts_with("com/jblend/")
        || cls.starts_with("com/sun/")
        || cls.starts_with("org/w3c/")
        || cls.starts_with("org/xml/")
}

fn detect_vendor_family(cls: &str) -> Option<&'static str> {
    if cls.starts_with("com/nokia/") {
        Some("nokia_ui")
    } else if cls.starts_with("com/siemens/") {
        Some("siemens")
    } else if cls.starts_with("com/motorola/") || cls.starts_with("com/hellomoto/") {
        Some("motorola")
    } else if cls.starts_with("com/sonyericsson/") {
        Some("sonyericsson")
    } else if cls.starts_with("com/samsung/") {
        Some("samsung")
    } else if cls.starts_with("com/mascotcapsule/") {
        Some("mascotcapsule")
    } else if cls.starts_with("javax/microedition/m3g/") {
        Some("m3g")
    } else if cls.starts_with("javax/microedition/media/") {
        Some("mmapi")
    } else if cls.starts_with("javax/microedition/rms/") {
        Some("rms")
    } else if cls.starts_with("com/vodafone/") || cls.starts_with("com/jblend/") {
        Some("vodafone_jblend")
    } else {
        None
    }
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
    fingerprints_jsonl: Option<&str>,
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
    let collect_fp = fingerprints_jsonl.is_some();
    let fp_list: Mutex<Vec<RomFingerprint>> = Mutex::new(Vec::new());

    std::thread::scope(|s| {
        for _ in 0..num_jobs {
            s.spawn(|| {
                let mut local_counts: BTreeMap<String, usize> = BTreeMap::new();
                let mut local_fps: Vec<RomFingerprint> = Vec::new();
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
                    let mut audio_formats: BTreeSet<String> = BTreeSet::new();
                    let mut image_formats: BTreeSet<String> = BTreeSet::new();
                    for name in jar.entries.keys() {
                        if let Some(cls) = name.strip_suffix(".class") {
                            guest_classes.insert(cls.to_string());
                        } else if collect_fp {
                            let lower = name.to_ascii_lowercase();
                            if lower.ends_with(".mid") || lower.ends_with(".midi") {
                                audio_formats.insert("MIDI".to_string());
                            } else if lower.ends_with(".wav") {
                                audio_formats.insert("WAV".to_string());
                            } else if lower.ends_with(".mp3") {
                                audio_formats.insert("MP3".to_string());
                            } else if lower.ends_with(".amr") {
                                audio_formats.insert("AMR".to_string());
                            } else if lower.ends_with(".png") {
                                image_formats.insert("PNG".to_string());
                            } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                                image_formats.insert("JPEG".to_string());
                            }
                        }
                    }

                    let mut jar_apis: BTreeSet<String> = BTreeSet::new();
                    let mut jar_classes: BTreeSet<String> = BTreeSet::new();
                    let mut vendor_apis: BTreeSet<String> = BTreeSet::new();
                    let mut uses_m3g = false;
                    let mut uses_mascot = false;
                    let mut uses_rms = false;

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
                                            if collect_fp {
                                                jar_classes.insert(cls.to_string());
                                                if let Some(v) = detect_vendor_family(cls) {
                                                    vendor_apis.insert(v.to_string());
                                                }
                                                if cls.starts_with("javax/microedition/m3g/") {
                                                    uses_m3g = true;
                                                } else if cls.starts_with("com/mascotcapsule/") {
                                                    uses_mascot = true;
                                                } else if cls.starts_with("javax/microedition/rms/") {
                                                    uses_rms = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if collect_fp {
                        let stem = jar_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("unknown");
                        let res_prof = ResolutionDetector::detect(
                            jar.manifest.as_ref(),
                            None,
                            jar_path.file_name().and_then(|s| s.to_str()),
                            Some(&jar),
                        );
                        let cldc_profile = jar
                            .manifest
                            .as_ref()
                            .and_then(|m| m.get("MicroEdition-Configuration"))
                            .map(|s| s.to_string());
                        let midp_profile = jar
                            .manifest
                            .as_ref()
                            .and_then(|m| m.get("MicroEdition-Profile"))
                            .map(|s| s.to_string());
                        local_fps.push(RomFingerprint {
                            jar_sha256: sha256_digest(&bytes),
                            jar_path: jar_path.to_string_lossy().to_string(),
                            normalized_title: normalize_game_title(stem),
                            cldc_profile,
                            midp_profile,
                            detected_resolution: format!("{}x{}", res_prof.width, res_prof.height),
                            resolution_source: format!("{:?}", res_prof.source),
                            vendor_apis: vendor_apis.into_iter().collect(),
                            audio_formats: audio_formats.into_iter().collect(),
                            image_formats: image_formats.into_iter().collect(),
                            uses_m3g,
                            uses_mascot,
                            uses_rms,
                            required_classes: jar_classes.into_iter().collect(),
                            required_methods: jar_apis.iter().cloned().collect(),
                        });
                    }

                    for api in jar_apis {
                        *local_counts.entry(api).or_insert(0) += 1;
                    }
                }

                let mut global = api_counts.lock().unwrap();
                for (k, v) in local_counts {
                    *global.entry(k).or_insert(0) += v;
                }
                if collect_fp && !local_fps.is_empty() {
                    let mut fps = fp_list.lock().unwrap();
                    fps.extend(local_fps);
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

    if let Some(fp_path) = fingerprints_jsonl {
        let mut fps = fp_list.into_inner().unwrap();
        fps.sort_by(|a, b| a.jar_path.cmp(&b.jar_path));
        if let Some(parent) = Path::new(fp_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let file = File::create(fp_path)
            .map_err(|e| format!("Failed to create {}: {}", fp_path, e))?;
        let mut writer = BufWriter::new(file);
        for fp in &fps {
            let line = serde_json::to_string(fp)
                .map_err(|e| format!("Failed to serialize fingerprint: {}", e))?;
            writeln!(writer, "{}", line)
                .map_err(|e| format!("Failed to write fingerprint: {}", e))?;
        }
        println!(
            " [SCAN-APIS] Wrote {} per-ROM Compatibility Fingerprints to {}",
            fps.len(),
            fp_path
        );
    }

    Ok(())
}
