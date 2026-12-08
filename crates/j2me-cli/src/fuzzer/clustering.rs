//! Systemic root-cause clustering and game-title normalization for large-scale
//! J2ME corpus sweeps.
//!
//! Normalizes obfuscated game class names (`a`, `b`, `c.d`) out of crash
//! signatures so that 1 systemic emulator fix maps to an entire cluster of
//! affected titles rather than per-game hacks.

use crate::fuzzer::anomaly_sentinel::{AnomalyKind, AnomalyReport, SentinelVerdict};
use serde::{Deserialize, Serialize};

/// Coarse failure bucket used for severity weighting in triage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureClass {
    Pass,
    HostPanic,
    WallTimeout,
    LoadError,
    FatalGuestException,
    DeadlockOrInfiniteLoop,
    BlackScreen,
    SilentExceptionLoop,
    VisualFreeze,
    MissingCriticalApi,
    SplashLoopSuspicious,
    SilentAudio,
    RmsError,
    AudioAnomaly,
    HeapLeak,
}

/// Result of classifying a single ROM benchmark run into a systemic cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootCauseClassification {
    pub failure_class: FailureClass,
    pub root_cause_key: String,
    pub subsystem: String,
}

/// Platform API prefixes whose missing methods represent systemic emulator gaps
/// (as opposed to obfuscated game classes like `a.b()V`).
const PLATFORM_PREFIXES: &[&str] = &[
    "javax/microedition/",
    "java/",
    "com/nokia/",
    "com/mascotcapsule/",
    "com/sonyericsson/",
    "com/siemens/",
    "com/samsung/",
    "com/motorola/",
    "com/vodafone/",
    "com/sprintpcs/",
    "com/jblend/",
    "com/sun/",
    "org/w3c/",
    "org/xml/",
];

pub fn is_platform_api(sig: &str) -> bool {
    let normalized = sig.replace('.', "/");
    PLATFORM_PREFIXES
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
}

/// Infers the emulator subsystem responsible for a given platform API signature.
pub fn infer_subsystem_from_api(sig: &str) -> &'static str {
    let s = sig.replace('.', "/");
    if s.starts_with("javax/microedition/m3g/") {
        "m3g"
    } else if s.starts_with("com/mascotcapsule/") {
        "mascot3d"
    } else if s.starts_with("com/nokia/") {
        "nokia_ui"
    } else if s.starts_with("javax/microedition/media/") {
        "audio"
    } else if s.starts_with("javax/microedition/rms/") {
        "rms"
    } else if s.starts_with("javax/microedition/lcdui/") {
        "lcdui"
    } else if s.starts_with("javax/microedition/io/") {
        "io"
    } else if s.starts_with("javax/microedition/midlet/") {
        "midlet"
    } else if s.starts_with("javax/microedition/") {
        "midp_ext"
    } else if s.starts_with("java/lang/") || s.starts_with("java/util/") || s.starts_with("java/io/") {
        "cldc"
    } else if s.starts_with("com/sonyericsson/")
        || s.starts_with("com/siemens/")
        || s.starts_with("com/samsung/")
        || s.starts_with("com/motorola/")
        || s.starts_with("com/vodafone/")
        || s.starts_with("com/sprintpcs/")
    {
        "vendor_api"
    } else {
        "vm"
    }
}

/// Picks the highest-signal platform API from an unhandled native list (sorted
/// by call count descending if available, falling back to deterministic lexical order).
pub fn pick_primary_platform_api(unhandled: &[(String, u64)]) -> Option<&str> {
    unhandled
        .iter()
        .filter(|(sig, _)| is_platform_api(sig))
        .max_by(|(a_sig, a_cnt), (b_sig, b_cnt)| a_cnt.cmp(b_cnt).then_with(|| b_sig.cmp(a_sig)))
        .map(|(sig, _)| sig.as_str())
}

/// Normalizes a `last_native_call` or stack frame into a platform-only anchor
/// so obfuscated game method names do not fragment clusters.
fn normalize_platform_anchor(last_native_call: Option<&str>) -> String {
    match last_native_call {
        Some(raw) if !raw.trim().is_empty() => {
            let trimmed = raw.trim();
            // Strip descriptor arguments if verbose, keep Class.method
            if let Some(paren_idx) = trimmed.find('(') {
                trimmed[..paren_idx].to_string()
            } else {
                trimmed.to_string()
            }
        }
        _ => "vm".to_string(),
    }
}

/// Normalizes an exception message/class into a concise class name.
fn normalize_exception_class(exc: &str) -> String {
    let trimmed = exc.trim();
    let without_prefix = trimmed.strip_prefix("EXC:").unwrap_or(trimmed);
    let cls = without_prefix
        .split([':', ' '])
        .next()
        .unwrap_or("UnknownException");
    if cls.is_empty() {
        "UnknownException".to_string()
    } else {
        cls.to_string()
    }
}

/// Inputs required to classify a ROM benchmark run into a normalized systemic cluster.
pub struct ClassificationInput<'a> {
    pub verdict: SentinelVerdict,
    pub wall_timeout: bool,
    pub load_error: Option<&'a str>,
    pub host_panic: Option<&'a str>,
    pub anomaly: Option<&'a AnomalyReport>,
    pub unhandled_natives: &'a [(String, u64)],
    pub last_native_call: Option<&'a str>,
    pub last_uncaught_exception: Option<&'a str>,
    pub swallowed_classes: &'a [String],
    pub audio_api_invoked: bool,
    pub audio_energy: f64,
    pub rms_errors: u64,
}

/// Produces a deterministic, systemic `RootCauseClassification`.
pub fn classify_root_cause(input: &ClassificationInput<'_>) -> RootCauseClassification {
    if let Some(panic_msg) = input.host_panic {
        let short = panic_msg
            .lines()
            .next()
            .unwrap_or("unknown")
            .chars()
            .take(96)
            .collect::<String>();
        return RootCauseClassification {
            failure_class: FailureClass::HostPanic,
            root_cause_key: format!("HOST_PANIC::{}", short),
            subsystem: "vm".to_string(),
        };
    }

    if input.wall_timeout {
        let anchor = normalize_platform_anchor(input.last_native_call);
        return RootCauseClassification {
            failure_class: FailureClass::WallTimeout,
            root_cause_key: format!("WALL_TIMEOUT::@{}", anchor),
            subsystem: infer_subsystem_from_api(&anchor).to_string(),
        };
    }

    if let Some(err) = input.load_error {
        let normalized = if err.contains("Invalid ZIP") || err.contains("zip") || err.contains("ZIP") {
            "InvalidZipArchive"
        } else if err.contains("MIDlet-1") || err.contains("manifest") || err.contains("Manifest") {
            "MissingOrMalformedManifest"
        } else if err.contains("ClassFile") || err.contains("magic") || err.contains("constant pool") {
            "MalformedClassFile"
        } else {
            "JarLoadFailure"
        };
        return RootCauseClassification {
            failure_class: FailureClass::LoadError,
            root_cause_key: format!("LOAD_ERROR::{}", normalized),
            subsystem: "classloader".to_string(),
        };
    }

    let primary_missing = pick_primary_platform_api(input.unhandled_natives);

    if let Some(report) = input.anomaly {
        match &report.kind {
            AnomalyKind::HostCrash { error } => {
                let short: String = error.chars().take(96).collect();
                return RootCauseClassification {
                    failure_class: FailureClass::HostPanic,
                    root_cause_key: format!("HOST_CRASH::{}", short),
                    subsystem: "vm".to_string(),
                };
            }
            AnomalyKind::FatalGuestException {
                exception_class, ..
            } => {
                let exc = normalize_exception_class(exception_class);
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::MissingCriticalApi,
                        root_cause_key: format!("MISSING_API::{}::causes({})", api, exc),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::FatalGuestException,
                    root_cause_key: format!("GUEST_EXC::{}@{}", exc, anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                };
            }
            AnomalyKind::SilentExceptionLoop { classes, .. } => {
                let mut sorted: Vec<String> = classes
                    .iter()
                    .map(|c| normalize_exception_class(c))
                    .collect();
                sorted.sort();
                sorted.dedup();
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::MissingCriticalApi,
                        root_cause_key: format!(
                            "MISSING_API::{}::silent_loop({})",
                            api,
                            sorted.join(",")
                        ),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::SilentExceptionLoop,
                    root_cause_key: format!("SILENT_EXC_LOOP::{}@{}", sorted.join(","), anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                };
            }
            AnomalyKind::DeadlockOrInfiniteLoop { details } => {
                let sub = if details.contains("Deadlock") || details.contains("deadlock") {
                    "DEADLOCK"
                } else {
                    "INFINITE_SPIN"
                };
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::DeadlockOrInfiniteLoop,
                        root_cause_key: format!("{}::with_unhandled({})", sub, api),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::DeadlockOrInfiniteLoop,
                    root_cause_key: format!("{}::@{}", sub, anchor),
                    subsystem: "scheduler".to_string(),
                };
            }
            AnomalyKind::BlackScreen { .. } => {
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::MissingCriticalApi,
                        root_cause_key: format!("BLACK_SCREEN::with_unhandled({})", api),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                if let Some(exc) = input.last_uncaught_exception {
                    return RootCauseClassification {
                        failure_class: FailureClass::BlackScreen,
                        root_cause_key: format!(
                            "BLACK_SCREEN::uncaught({})",
                            normalize_exception_class(exc)
                        ),
                        subsystem: "lcdui".to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::BlackScreen,
                    root_cause_key: format!("BLACK_SCREEN::@{}", anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                };
            }
            AnomalyKind::VisualFreeze { .. } => {
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::VisualFreeze,
                        root_cause_key: format!("VISUAL_FREEZE::with_unhandled({})", api),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::VisualFreeze,
                    root_cause_key: format!("VISUAL_FREEZE::@{}", anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                };
            }
            AnomalyKind::AudioAnomaly { details } => {
                let kind = if details.contains("NaN") || details.contains("Inf") {
                    "NonFiniteSample"
                } else if details.contains("clip") || details.contains("Clip") {
                    "HardClipping"
                } else {
                    "AudioFault"
                };
                return RootCauseClassification {
                    failure_class: FailureClass::AudioAnomaly,
                    root_cause_key: format!("AUDIO_ANOMALY::{}", kind),
                    subsystem: "audio".to_string(),
                };
            }
            AnomalyKind::HeapLeak { .. } => {
                return RootCauseClassification {
                    failure_class: FailureClass::HeapLeak,
                    root_cause_key: "HEAP_LEAK::gc_unreclaimed".to_string(),
                    subsystem: "gc".to_string(),
                };
            }
            AnomalyKind::SplashLoopStuck { .. } | AnomalyKind::InputDecoupledIgnored { .. } => {
                if let Some(api) = primary_missing {
                    return RootCauseClassification {
                        failure_class: FailureClass::MissingCriticalApi,
                        root_cause_key: format!("SPLASH_STUCK::with_unhandled({})", api),
                        subsystem: infer_subsystem_from_api(api).to_string(),
                    };
                }
                let anchor = normalize_platform_anchor(input.last_native_call);
                return RootCauseClassification {
                    failure_class: FailureClass::SplashLoopSuspicious,
                    root_cause_key: format!("SPLASH_STUCK::@{}", anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                };
            }
        }
    }

    // Verdict-based fallback when no specific AnomalyReport was recorded
    match input.verdict {
        SentinelVerdict::FullGameplayPass | SentinelVerdict::MenuReachedPass => {
            if let Some(api) = primary_missing {
                return RootCauseClassification {
                    failure_class: FailureClass::MissingCriticalApi,
                    root_cause_key: format!("MISSING_API::{}", api),
                    subsystem: infer_subsystem_from_api(api).to_string(),
                };
            }
            if input.audio_api_invoked && input.audio_energy < 1e-6 {
                return RootCauseClassification {
                    failure_class: FailureClass::SilentAudio,
                    root_cause_key: "SILENT_AUDIO::api_invoked_zero_energy".to_string(),
                    subsystem: "audio".to_string(),
                };
            }
            if input.rms_errors > 0 {
                return RootCauseClassification {
                    failure_class: FailureClass::RmsError,
                    root_cause_key: "RMS_ERROR::record_store_failure".to_string(),
                    subsystem: "rms".to_string(),
                };
            }
            RootCauseClassification {
                failure_class: FailureClass::Pass,
                root_cause_key: "PASS".to_string(),
                subsystem: "none".to_string(),
            }
        }
        SentinelVerdict::SplashLoopSuspicious => {
            if let Some(api) = primary_missing {
                RootCauseClassification {
                    failure_class: FailureClass::MissingCriticalApi,
                    root_cause_key: format!("SPLASH_STUCK::with_unhandled({})", api),
                    subsystem: infer_subsystem_from_api(api).to_string(),
                }
            } else {
                let anchor = normalize_platform_anchor(input.last_native_call);
                RootCauseClassification {
                    failure_class: FailureClass::SplashLoopSuspicious,
                    root_cause_key: format!("SPLASH_STUCK::@{}", anchor),
                    subsystem: infer_subsystem_from_api(&anchor).to_string(),
                }
            }
        }
        SentinelVerdict::SilentExceptionFailure => {
            let mut sorted: Vec<String> = input
                .swallowed_classes
                .iter()
                .map(|c| normalize_exception_class(c))
                .collect();
            sorted.sort();
            sorted.dedup();
            RootCauseClassification {
                failure_class: FailureClass::SilentExceptionLoop,
                root_cause_key: format!("SILENT_EXC_LOOP::{}", sorted.join(",")),
                subsystem: "vm".to_string(),
            }
        }
        SentinelVerdict::HardAnomaly => {
            if let Some(api) = primary_missing {
                RootCauseClassification {
                    failure_class: FailureClass::MissingCriticalApi,
                    root_cause_key: format!("MISSING_API::{}", api),
                    subsystem: infer_subsystem_from_api(api).to_string(),
                }
            } else {
                RootCauseClassification {
                    failure_class: FailureClass::BlackScreen,
                    root_cause_key: "HARD_ANOMALY::unclassified".to_string(),
                    subsystem: "vm".to_string(),
                }
            }
        }
        SentinelVerdict::LoadError => RootCauseClassification {
            failure_class: FailureClass::LoadError,
            root_cause_key: "LOAD_ERROR::JarLoadFailure".to_string(),
            subsystem: "classloader".to_string(),
        },
        SentinelVerdict::Panic => RootCauseClassification {
            failure_class: FailureClass::HostPanic,
            root_cause_key: "HOST_PANIC::unknown".to_string(),
            subsystem: "vm".to_string(),
        },
    }
}

/// Strips resolution, device, and region suffixes from a ROM filename/stem so
/// multiple builds of the same title (e.g. `Asphalt6-240x320-K800i-RUS.jar`)
/// collapse to one canonical title (`asphalt6`) when counting unique affected games.
pub fn normalize_game_title(stem: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    let lower = lower.strip_suffix(".jar").unwrap_or(&lower);
    let tokens: Vec<&str> = lower
        .split(['-', '_', ' ', '.', '(', ')', '[', ']'])
        .filter(|t| !t.is_empty())
        .collect();

    let mut kept = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        // Never drop the first token (could be e.g. "007" or "3d")
        if idx > 0 && is_variant_suffix(tok) {
            continue;
        }
        kept.push(*tok);
    }
    if kept.is_empty() {
        lower.to_string()
    } else {
        kept.join("_")
    }
}

fn is_variant_suffix(tok: &str) -> bool {
    // Resolution tags: 128, 176, 240, 320, 128x160, 176x220, 240x320, 320x240, 360x640
    if matches!(
        tok,
        "128" | "176" | "240" | "320" | "360" | "480" | "640" | "128x128" | "128x160" | "176x208"
            | "176x220" | "208x208" | "240x320" | "240x400" | "320x240" | "360x640"
            // Region / language tags
            | "en" | "eng" | "ru" | "rus" | "chn" | "cn" | "zh" | "de" | "fr" | "es" | "it" | "pl"
            | "cz" | "pt" | "br" | "jp" | "kr" | "multi" | "ml" | "eu" | "us"
            // Device / vendor tags
            | "se" | "s40" | "s60" | "s60v2" | "s60v3" | "s60v5" | "nokia" | "moto" | "k800"
            | "k800i" | "k750" | "k750i" | "w810" | "w810i" | "n73" | "n95" | "e71" | "v3"
            | "samsung" | "siemens" | "lg" | "sony" | "j2me" | "midp2" | "midp1" | "touch"
            | "bt" | "3d" | "2d" | "fix" | "fixed" | "cracked" | "retail" | "demo" | "full"
    ) {
        return true;
    }
    // Generic WxH resolution pattern
    if let Some((w, h)) = tok.split_once('x') {
        if !w.is_empty()
            && !h.is_empty()
            && w.chars().all(|c| c.is_ascii_digit())
            && h.chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_platform_api_filtering_ignores_obfuscated_game_classes() {
        let unhandled = vec![
            ("a.b()V".to_string(), 999),
            (
                "javax/microedition/m3g/SkinnedMesh.getBoneTransform()V".to_string(),
                4,
            ),
            ("c/d.e(I)I".to_string(), 50),
        ];
        assert_eq!(
            pick_primary_platform_api(&unhandled),
            Some("javax/microedition/m3g/SkinnedMesh.getBoneTransform()V")
        );
        assert_eq!(
            infer_subsystem_from_api("javax/microedition/m3g/SkinnedMesh.getBoneTransform()V"),
            "m3g"
        );
    }

    #[test]
    fn test_black_screen_clusters_by_missing_platform_api() {
        let report = AnomalyReport {
            tick: 185,
            kind: AnomalyKind::BlackScreen { ticks_count: 185 },
            total_instructions: 100_000,
            active_threads: 1,
            summary: "black".to_string(),
            debug_context: None,
        };
        let unhandled = vec![(
            "com/mascotcapsule/micro3d/v3/Graphics3D.renderPrimitives()V".to_string(),
            12,
        )];
        let res = classify_root_cause(&ClassificationInput {
            verdict: SentinelVerdict::HardAnomaly,
            wall_timeout: false,
            load_error: None,
            host_panic: None,
            anomaly: Some(&report),
            unhandled_natives: &unhandled,
            last_native_call: Some("Graphics.fillRect"),
            last_uncaught_exception: None,
            swallowed_classes: &[],
            audio_api_invoked: false,
            audio_energy: 0.0,
            rms_errors: 0,
        });
        assert_eq!(res.failure_class, FailureClass::MissingCriticalApi);
        assert_eq!(res.subsystem, "mascot3d");
        assert!(res
            .root_cause_key
            .starts_with("BLACK_SCREEN::with_unhandled(com/mascotcapsule/micro3d/v3/"));
    }

    #[test]
    fn test_normalize_game_title_collapses_variants() {
        assert_eq!(
            normalize_game_title("DoomIIRPG-320x240.jar"),
            "doomiirpg"
        );
        assert_eq!(
            normalize_game_title("JellyMatch-K800i-240"),
            "jellymatch"
        );
        assert_eq!(
            normalize_game_title("007-CHN.jar"),
            "007"
        );
        assert_eq!(
            normalize_game_title("BombermanPanic-176"),
            normalize_game_title("BombermanPanic-240x320-RUS")
        );
    }
}
