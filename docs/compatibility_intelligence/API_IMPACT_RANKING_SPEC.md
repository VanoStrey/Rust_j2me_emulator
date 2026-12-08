# Compatibility Fingerprint, Root-Cause Taxonomy & API Impact Ranking Spec

> **Goal**: Combine static JAR analysis (`api_scanner.rs`) with dynamic runtime telemetry (`bench.rs` / `WhiteBoxState`) so agents fix systemic emulator defects in strict descending order of corpus impact.

---

## 1. Per-ROM Compatibility Fingerprint Schema (Proposal)

Currently `crates/j2me-cli/src/fuzzer/api_scanner.rs` (`L11-196`) only aggregates global `jar_count` across 12 prefixes. Extend it to emit one JSON record per JAR (keyed by `jar_sha256`), reusing `JarArchive`, `Manifest`, `ResolutionDetector`, and `ClassFile::parse`:

```json
{
  "jar_sha256": "...",
  "normalized_title": "heroofsparta",
  "relative_path": "Games/HeroOfSparta.jar",
  "cldc_profile": "CLDC-1.1",
  "midp_profile": "MIDP-2.0",
  "detected_resolution": "240x320",
  "resolution_source": "BYTECODE_INSPECTION",
  "vendor_apis": ["nokia_ui", "gameloft"],
  "jsr_dependencies": ["JSR-135", "JSR-184"],
  "graphics_3d": ["M3G"],
  "audio_formats": ["MIDI", "WAV"],
  "image_formats": ["PNG"],
  "uses_rms": true,
  "required_classes": ["javax/microedition/lcdui/Canvas", "..."],
  "required_methods": ["javax/microedition/lcdui/Graphics.drawRGB:([IIIIIIIZ)V"],
  "required_fields": ["javax/microedition/lcdui/Canvas.KEY_NUM5:I"],
  "runtime_summary": {
    "stage_reached": "L6",
    "device_profile": "NokiaN95_240x320",
    "invoked_api_counts": {"javax/microedition/lcdui/Graphics.drawImage": 1420},
    "unhandled_natives": [],
    "failure_class": "Pass",
    "root_cause_key": "PASS"
  }
}
```

### Required Extensions to `api_scanner.rs`
1. **Unify Prefix List**: Merge `api_scanner.rs:27-40` with `clustering.rs:41-56` (adding `com/jblend/`, `com/sun/`, `com/hellomoto/`, `com/vodafone/`, `com/sprintpcs/`).
2. **Full ConstantPool Extraction**: Scan `MethodRef`, `InterfaceMethodRef`, `FieldRef`, and `Class` (superclasses/interfaces), excluding classes defined inside the JAR itself (`!guest_classes.contains`).
3. **Resource & Manifest Extraction**: Inspect `MANIFEST.MF` (`MicroEdition-Configuration`, `MicroEdition-Profile`) and JAR entry extensions/magic bytes (`.mid`, `.wav`, `.mp3`, `.amr`, `.m3g`, `.mbac`, `.png`, `.jpg`).
4. **Compliance Cross-Reference**: Join `required_methods` against `docs/01_SPEC_COMPLIANCE_MATRIX.md` (`REAL` vs `STUB` vs `MISSING`) so unimplemented dependencies are flagged statically before execution.

---

## 2. Expanded 11-Class Root-Cause Taxonomy (Proposal)

Currently `clustering.rs` (`L33-37`) shares classification duties with a duplicate `batch::classify_crash_cluster` (`batch.rs:800-855`), and over-attributes crashes to high-frequency `unhandled_natives` while stripping method descriptors (`normalize_platform_anchor`).

1. **Retire `batch::classify_crash_cluster`** and route all callers through `clustering::classify_root_cause`.
2. **Preserve Full Descriptors** in `root_cause_key` (e.g. `Graphics.drawRGB:([IIIIIIIZ)V` instead of `Graphics.drawRGB`), preventing overloaded method conflation.
3. **Separate `MISSING_API` vs. `API_SEMANTICS`**:
   - `MISSING_API`: `unhandled_natives` non-empty on the crashing/failing call path OR `NoSuchMethodError` / `NoClassDefFoundError` for a platform prefix.
   - `API_SEMANTICS`: Implemented `NativeBridge` method returned an unexpected value/exception or triggered a downstream guest NPE/AIOOBE (e.g. `RecordStore.setRecord` or `Graphics.drawRegion` transform edge case).
4. **Canonical 11 Failure Classes**:
   `CLASS_LOADING` | `MISSING_API` | `API_SEMANTICS` | `THREADING` | `LIFECYCLE` | `GRAPHICS` | `AUDIO` | `PERSISTENCE` | `DEVICE_PROFILE` | `TIMING` | `MEMORY`.

---

## 3. API Impact Ranking Formula & 4-Level Attribution

Static presence in bytecode MUST NOT be treated as proof of a compatibility defect. Every API dependency is tracked across 4 attribution levels:
1. **`PRESENT`**: Referenced in JAR constant pool (`MethodRef` / `InterfaceMethodRef` / `FieldRef`).
2. **`INVOKED`**: Actually executed at runtime during dynamic runs.
3. **`ON_FAIL_PATH`**: Observed in `recent_native_calls` / `last_native_call` / call stack immediately prior to a failure below `L6`.
4. **`CAUSAL_DEFECT`**: Directly identified as `unhandled_native` or confirmed by reproducer / differential oracle as the cause of failure.

Rank every candidate systemic issue / API defect using deduplicated `normalized_title` counts (never raw duplicate JAR variants), weighting by attribution level (`CAUSAL_DEFECT = 1.0`, `ON_FAIL_PATH = 0.7`, `INVOKED = 0.3`, `PRESENT = 0.05`):

$$\text{Priority} = \frac{\text{AffectedTitles} \times \text{SeverityWeight} \times \text{Confidence}}{\text{EstimatedFixCost}} + \text{ProdSignalBonus}$$

Where:
- **$\text{AffectedTitles}$**: Count of unique `normalized_title`s blocked at `L0..L5` with matching `root_cause_key` (or statically depending on a `MISSING`/`STUB` API and failing below `L6`).
- **$\text{SeverityWeight}$**: `L0/L1` boot/crash blocker = `10.0`; `L2` black/uniform screen = `8.0`; `L3/L4` input/menu stall = `6.0`; `L5` loop stall = `4.0`; `L7/L8` audio/RMS = `2.0`.
- **$\text{Confidence} \in [0.2, 1.0]$**: `1.0` if confirmed by deterministic reproducer + differential oracle mismatch or direct `unhandled_native`; `0.6` if inferred from stack/last-native-call; `0.3` if static-only or multi-exception ambiguity.
- **$\text{EstimatedFixCost} \in \{1, 2, 3, 5\}$**: `1` = single missing/wrong `NativeBridge` method; `2` = subsystem semantic fix (`LCDUI`/`RMS`/`M3G` op); `3` = VM/scheduler/GC contract change; `5` = new JSR subsystem.
- **$\text{ProdSignalBonus}$**: Weighted bonus from `sync_prod_signals.py` (`compat_votes`, `client_errors`, `feedback`), when present.

---

## 4. Machine-Readable Issue Package Schema (Agent Handoff)

```json
{
  "issue_id": "CLUSTER-042",
  "game_id": "HeroOfSparta",
  "rom_sha256": "689c21533195544e6ef76bc98b01f7f222a6b78d29919c874d98220ca253e982",
  "device_profile": "Generic240x320",
  "stage_reached": "L2",
  "target_stage": "L5",
  "failure_class": "API_SEMANTICS",
  "root_cause_key": "API_SEMANTICS::javax/microedition/rms/RecordStore.setRecord:(I[BII)V",
  "missing_api": [],
  "affected_titles": 14,
  "priority_score": 84.0,
  "minimal_replay_path": "crashes/minimal/HeroOfSparta_min.json",
  "precrash_j2ss_path": null,
  "runtime_trace": "RecordStore.openRecordStore(a) -> setRecord(5) -> getNumRecords()==1 -> getRecord(4) throws InvalidRecordIDException -> h.av:18 NPE",
  "reference_result": {
    "oracle": "freej2me",
    "oracle_stage": "L5",
    "divergence": "FreeJ2ME throws InvalidRecordIDException on setRecord(5) leaving store empty"
  }
}
```
