# 01. Specification Compliance Matrix (Programmatic Source Inventory)

> [!IMPORTANT]
> **Auto-Generated Canonical Artifact — DO NOT HAND-EDIT.**
> Generated deterministically from `crates/j2me-core`, `crates/j2me-stdlib`, and `crates/j2me-wasm` via `python3 scripts/generate_spec_matrix.py`.
> Verified on every check run via `python3 scripts/generate_spec_matrix.py --check` in `./scripts/agent_check.sh`.

## 1. Executive Telemetry Snapshot

| Subsystem Metric | Live Code Value | Omega Target | Status |
|---|---|---|---|
| **Target Profile Classes Audited** | `129` classes (`REAL`: `65`, `PARTIAL`: `22`, `STUB`: `14`, `MISSING`: `28`) | `REAL` on JP-8 + Nokia S40/S60 (`0 STUB` fallbacks) | IN PROGRESS |
| **JVM Bytecode Opcodes Decoded** (`instruction.rs`) | `171` opcodes; unknown -> `Nop` | All CLDC 1.1 opcodes; unknown -> `VerifyError`/`VirtualMachineError` | IN PROGRESS |
| **Guest-Path `.unwrap()` in `interpreter.rs`** | `104` sites | `0` sites (`Result` propagation only) | BLOCKER (Stage 1) |
| **WASM C-ABI Pointer Hygiene** (`j2me-wasm/src/lib.rs`) | `61` exports (`12` ptr-taking; unvalidated: `emu_read_audio_samples`, `emu_get_audio_stats`) | `0` unvalidated raw pointer exports + `emu_set_sound` (`missing`) | BLOCKER (Stage 1) |
| **GC Native Peer Root Discipline** (`emulator.rs`) | Weak native peer maps / `displayable_commands` rooted=`True` | Weak peer maps retained post-mark + strong active callback roots | PASS: exact trace & weak peer retention |

---

## 2. Domain Summary (Sony Ericsson JP-8 + Nokia S40/S60)

| JSR / Domain | Total Classes | `REAL` | `PARTIAL` | `STUB` | `MISSING` |
|---|---:|---:|---:|---:|---:|
| CLDC 1.1 (`java.lang`) | 17 | 13 | 4 | 0 | 0 |
| CLDC 1.1 (`java.lang.ref`) | 1 | 0 | 0 | 0 | 1 |
| CLDC 1.1 (`java.io`) | 10 | 7 | 2 | 0 | 1 |
| CLDC 1.1 (`java.util`) | 10 | 7 | 2 | 0 | 1 |
| JSR-177 (`java.security`) | 1 | 1 | 0 | 0 | 0 |
| MIDP 2.0 (`midlet`) | 1 | 0 | 1 | 0 | 0 |
| MIDP 2.0 (`lcdui`) | 21 | 13 | 3 | 1 | 4 |
| MIDP 2.0 (`lcdui.game`) | 5 | 5 | 0 | 0 | 0 |
| MIDP 2.0 (`rms`) | 2 | 2 | 0 | 0 | 0 |
| MIDP 2.0 (`io` GCF) | 3 | 0 | 0 | 3 | 0 |
| Nokia UI (`com.nokia.mid`) | 5 | 4 | 1 | 0 | 0 |
| Vendor (`Siemens`/`Motorola`) | 2 | 0 | 0 | 2 | 0 |
| JSR-135 (`media`) | 2 | 0 | 2 | 0 | 0 |
| JSR-135 (`media.control`) | 2 | 2 | 0 | 0 | 0 |
| JSR-184 (`m3g`) | 30 | 8 | 7 | 3 | 12 |
| MascotCapsule v3 | 10 | 3 | 0 | 0 | 7 |
| JSR-75 (`io.file`) | 2 | 0 | 0 | 0 | 2 |
| JSR-82 (`bluetooth`) | 3 | 0 | 0 | 3 | 0 |
| JSR-120 (`wma`) | 2 | 0 | 0 | 2 | 0 |
| **TOTAL** | **129** | **65** | **22** | **14** | **28** |

### Status Definitions
- **`REAL`**: Backed by genuine VM/native state, graphics rasterization, audio synthesis, or persistence with `>= 70%` standard method coverage and no silent semantic falsification.
- **`PARTIAL`**: Core paths work in real games, but specific contract gaps remain (e.g., `Class.forName` missing `ClassNotFoundException`, monospace `Font` metrics, procedural MIDI instead of GM Wavetable, `Graphics3D` missing near-plane clipping).
- **`STUB`**: Matched in `NativeBridge` (or generic 3D catch-all) returning synthetic constants, empty streams, or empty scene objects (`Loader.load`) without real execution.
- **`MISSING`**: No dedicated class handler in `NativeBridge`; falls through to generic stub fallback (or throws `ClassNotFoundException` once `strict_mode = true` is enforced in Stage 2).

---

## 3. Class-by-Class Compliance Matrix

| Domain | Class (`internal/Name`) | Hierarchy Registered | `native_bridge.rs` Lines | Method Coverage | Status | Code-Grounded Audit Note |
|---|---|:---:|---|---:|:---:|---|
| CLDC 1.1 (`java.lang`) | `java/lang/Object` | Yes | L379–L544 | `8/8` | **REAL** | Monitor wait/notify + identity hash + equals |
| CLDC 1.1 (`java.lang`) | `java/lang/Class` | No | L622–L707 | `5/8` | **PARTIAL** | `forName` never throws `ClassNotFoundException`; `isInstance` hardcoded to `1` |
| CLDC 1.1 (`java.lang`) | `java/lang/System` | No | L264–L337 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Runtime` | No | L365–L383 | `4/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Thread` | No | L757–L930 | `9/12` | **PARTIAL** | Green threads work; priority scheduling ignored in Scheduler |
| CLDC 1.1 (`java.lang`) | `java/lang/Throwable` | Yes | L710–L754 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | L1803–L2427 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | L2430–L2801 | `13/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | L933–L1011 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | L2804–L2891 | `10/15` | **PARTIAL** | Covers 10/15 standard methods |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | L2893–L2964 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | L3059–L3221 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | L3223–L3386 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | L2966–L2999 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | L3001–L3057 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | L3001–L3057 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | L3001–L3057 | `6/9` | **PARTIAL** | Covers 6/9 standard methods |
| CLDC 1.1 (`java.lang.ref`) | `java/lang/ref/WeakReference` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.io`) | `java/io/InputStream` | Yes | L1022–L1161 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayInputStream` | No | L1022–L1161 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataInputStream` | No | L1164–L1373 | `18/18` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStream` | Yes | L1376–L1576 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayOutputStream` | No | L1376–L1576 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataOutputStream` | No | L1376–L1576 | `14/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/PrintStream` | No | L340–L362 | `3/7` | **PARTIAL** | Covers 3/7 standard methods |
| CLDC 1.1 (`java.io`) | `java/io/Reader` | Yes | L1579–L1800 | `5/8` | **PARTIAL** | Covers 5/8 standard methods |
| CLDC 1.1 (`java.io`) | `java/io/InputStreamReader` | Yes | L1579–L1800 | `5/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStreamWriter` | No | L11483 (fallback) | `0/4` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | L3626–L4045 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | L3626–L4045 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | L4048–L4252 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | L4255–L4312 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | L4315–L4358 | `3/6` | **PARTIAL** | Covers 3/6 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | L3435–L3473 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | L3389–L3432 | `5/8` | **PARTIAL** | Covers 5/8 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | L11483 (fallback) | `0/6` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | L4361–L4437 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | L4439–L4469 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | L3476–L3623 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | L4472–L4503 | `6/10` | **PARTIAL** | Covers 6/10 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | L4506–L4649 | `13/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | L4686–L4995 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | L4686–L4995 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | L7771–L8254 | `29/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | L5870–L6121 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | L6124–L6251 | `15/15` | **PARTIAL** | Fixed 8x8 monospace cell (`char_width` ignores glyph width) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | L5089–L5119 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | L5265–L5406 | `8/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | L5408–L5631 | `15/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | L4997–L5083 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | L5085–L5087 | `0/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | L5685–L5775 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | L5182–L5263 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | L5633–L5683 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | L5777–L5867 | `8/12` | **PARTIAL** | Covers 8/12 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | L5121–L5179 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | L5408–L5631 | `12/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | L11483 (fallback) | `0/5` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | L11483 (fallback) | `0/9` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | L11483 (fallback) | `0/2` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | L4686–L4995 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | L6261–L7078 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | L6261–L7078 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | L7318–L7768 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | L7081–L7315 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | L9438–L9775 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | L9778–L9958 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | L9961–L10006 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | L10009–L10073 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | L10009–L10073 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | L4686–L4995 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | L8257–L8350 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | L8352–L8933 | `7/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | L8936–L8953 | `3/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | L8956–L9066 | `7/11` | **PARTIAL** | Covers 7/11 standard methods |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | L10166–L10177 | `1/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | L10166–L10177 | `0/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | L9069–L9191 | `4/4` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | L9193–L9352 | `14/16` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | L9354–L9399 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | L9401–L9435 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | L10234–L10245, L10837–L11202 | `7/10` | **PARTIAL** | Z-buffer + perspective UV work; missing near-plane clipping & bilinear filter |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | L10247–L10252 | `1/1` | **STUB** | Returns empty `[World]` without parsing `.m3g` binary stream |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | L11451–L11481 (catch-all) | `0/12` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | L11451–L11481 (catch-all) | `0/13` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | L11441–L11458 | `1/10` | **PARTIAL** | Covers 1/10 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | L10254–L10317 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | L10254–L10317 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | L10461–L10530 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | L11451–L11481 (catch-all) | `0/10` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | L10319–L10459 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | L10532–L10591 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | L10593–L10671 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | L10673–L10716 | `1/2` | **PARTIAL** | Covers 1/2 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | L10673–L10716 | `2/3` | **PARTIAL** | Covers 2/3 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | L10806–L10835 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | L11451–L11481 (catch-all) | `0/7` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | L10770–L10804 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | L11451–L11481 (catch-all) | `0/8` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | No | L10718–L10754 | `4/6` | **PARTIAL** | Covers 4/6 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | L10756–L10768 | `3/7` | **PARTIAL** | Covers 3/7 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | L10180–L10232 | `7/9` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/RayIntersection` | Yes | L11451–L11481 (catch-all) | `0/10` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationController` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationTrack` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/KeyframeSequence` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Graphics3D` | No | L11451–L11481 (catch-all) | `0/8` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Figure` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/ActionTable` | No | L11451–L11481 (catch-all) | `0/4` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/FigureLayout` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Effect3D` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Texture` | No | L11451–L11481 (catch-all) | `0/2` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Light` | No | L11451–L11481 (catch-all) | `0/4` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Vector3D` | No | L11223–L11346 | `11/11` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/AffineTrans` | No | L11348–L11439 | `7/10` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Util3D` | No | L11205–L11221 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | L11483 (fallback) | `0/15` | **MISSING** | Not dispatched in NativeBridge |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | L10076–L10132 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | L10076–L10132 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | L10076–L10132 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | L10135–L10163 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | L10135–L10163 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
