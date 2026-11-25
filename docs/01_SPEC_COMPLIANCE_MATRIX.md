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
| **Guest-Path `.unwrap()` in `interpreter.rs`** | `0` sites | `0` sites (`Result` propagation only) | PASS |
| **WASM C-ABI Pointer Hygiene** (`j2me-wasm/src/lib.rs`) | `62` exports (`12` ptr-taking; unvalidated: none) | `0` unvalidated raw pointer exports + `emu_set_sound` (`present`) | PASS |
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
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | L1803–L2424 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | L2427–L2797 | `13/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | L933–L1011 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | L2800–L2887 | `10/15` | **PARTIAL** | Covers 10/15 standard methods |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | L2889–L2960 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | L3055–L3217 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | L3219–L3382 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | L2962–L2995 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | L2997–L3053 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | L2997–L3053 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | L2997–L3053 | `6/9` | **PARTIAL** | Covers 6/9 standard methods |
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
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | L3622–L4041 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | L3622–L4041 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | L4044–L4248 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | L4251–L4308 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | L4311–L4354 | `3/6` | **PARTIAL** | Covers 3/6 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | L3431–L3469 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | L3385–L3428 | `5/8` | **PARTIAL** | Covers 5/8 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | L11483 (fallback) | `0/6` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | L4357–L4433 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | L4435–L4465 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | L3472–L3619 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | L4468–L4499 | `6/10` | **PARTIAL** | Covers 6/10 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | L4502–L4645 | `13/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | L4682–L4991 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | L4682–L4991 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | L7767–L8250 | `29/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | L5866–L6117 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | L6120–L6247 | `15/15` | **PARTIAL** | Fixed 8x8 monospace cell (`char_width` ignores glyph width) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | L5085–L5115 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | L5261–L5402 | `8/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | L5404–L5627 | `15/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | L4993–L5079 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | L5081–L5083 | `0/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | L5681–L5771 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | L5178–L5259 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | L5629–L5679 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | L5773–L5863 | `8/12` | **PARTIAL** | Covers 8/12 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | L5117–L5175 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | L5404–L5627 | `12/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | L11483 (fallback) | `0/5` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | L11483 (fallback) | `0/9` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | L11483 (fallback) | `0/2` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | L4682–L4991 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | L6257–L7074 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | L6257–L7074 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | L7314–L7764 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | L7077–L7311 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | L9433–L9770 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | L9773–L9953 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | L9956–L10001 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | L10004–L10068 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | L10004–L10068 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | L4682–L4991 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | L8253–L8345 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | L8347–L8928 | `7/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | L8931–L8948 | `3/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | L8951–L9061 | `7/11` | **PARTIAL** | Covers 7/11 standard methods |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | L10161–L10172 | `1/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | L10161–L10172 | `0/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | L9064–L9186 | `4/4` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | L9188–L9347 | `14/16` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | L9349–L9394 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | L9396–L9430 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | L10229–L10240, L10832–L11197 | `7/10` | **PARTIAL** | Z-buffer + perspective UV work; missing near-plane clipping & bilinear filter |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | L10242–L10247 | `1/1` | **STUB** | Returns empty `[World]` without parsing `.m3g` binary stream |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | L11451–L11481 (catch-all) | `0/12` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | L11451–L11481 (catch-all) | `0/13` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | L11436–L11453 | `1/10` | **PARTIAL** | Covers 1/10 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | L10249–L10312 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | L10249–L10312 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | L10456–L10525 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | L11451–L11481 (catch-all) | `0/10` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | L10314–L10454 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | L10527–L10586 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | L10588–L10666 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | L10668–L10711 | `1/2` | **PARTIAL** | Covers 1/2 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | L10668–L10711 | `2/3` | **PARTIAL** | Covers 2/3 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | L10801–L10830 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | L11451–L11481 (catch-all) | `0/7` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | L10765–L10799 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | L11451–L11481 (catch-all) | `0/8` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | No | L10713–L10749 | `4/6` | **PARTIAL** | Covers 4/6 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | L10751–L10763 | `3/7` | **PARTIAL** | Covers 3/7 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | L10175–L10227 | `7/9` | **REAL** | Implemented & backed by native state |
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
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Vector3D` | No | L11218–L11341 | `11/11` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/AffineTrans` | No | L11343–L11434 | `7/10` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Util3D` | No | L11200–L11216 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | L11483 (fallback) | `0/15` | **MISSING** | Not dispatched in NativeBridge |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | L10071–L10127 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | L10071–L10127 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | L10071–L10127 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | L10130–L10158 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | L10130–L10158 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
