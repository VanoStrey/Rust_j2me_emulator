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
| **GC Native Peer Root Discipline** (`emulator.rs`) | Unconditional map pinning / `displayable_commands` rooted=`False` | Weak peer maps retained post-mark + strong active callback roots | BLOCKER (Stage 1): unconditional map key pinning + missing `displayable_commands` |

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
| CLDC 1.1 (`java.lang`) | `java/lang/Class` | No | L615–L700 | `5/8` | **PARTIAL** | `forName` never throws `ClassNotFoundException`; `isInstance` hardcoded to `1` |
| CLDC 1.1 (`java.lang`) | `java/lang/System` | No | L264–L337 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Runtime` | No | L365–L376 | `4/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Thread` | No | L750–L923 | `9/12` | **PARTIAL** | Green threads work; priority scheduling ignored in Scheduler |
| CLDC 1.1 (`java.lang`) | `java/lang/Throwable` | Yes | L703–L747 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | L1796–L2417 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | L2420–L2791 | `13/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | L926–L1004 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | L2794–L2881 | `10/15` | **PARTIAL** | Covers 10/15 standard methods |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | L2883–L2954 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | L3049–L3211 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | L3213–L3376 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | L2956–L2989 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | L2991–L3047 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | L2991–L3047 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | L2991–L3047 | `6/9` | **PARTIAL** | Covers 6/9 standard methods |
| CLDC 1.1 (`java.lang.ref`) | `java/lang/ref/WeakReference` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.io`) | `java/io/InputStream` | Yes | L1015–L1154 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayInputStream` | No | L1015–L1154 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataInputStream` | No | L1157–L1366 | `18/18` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStream` | Yes | L1369–L1569 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayOutputStream` | No | L1369–L1569 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataOutputStream` | No | L1369–L1569 | `14/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/PrintStream` | No | L340–L362 | `3/7` | **PARTIAL** | Covers 3/7 standard methods |
| CLDC 1.1 (`java.io`) | `java/io/Reader` | Yes | L1572–L1793 | `5/8` | **PARTIAL** | Covers 5/8 standard methods |
| CLDC 1.1 (`java.io`) | `java/io/InputStreamReader` | Yes | L1572–L1793 | `5/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStreamWriter` | No | L11483 (fallback) | `0/4` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | L3616–L4035 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | L3616–L4035 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | L4038–L4242 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | L4245–L4302 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | L4305–L4348 | `3/6` | **PARTIAL** | Covers 3/6 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | L3425–L3463 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | L3379–L3422 | `5/8` | **PARTIAL** | Covers 5/8 standard methods |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | L11483 (fallback) | `0/6` | **MISSING** | Not dispatched in NativeBridge |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | L4351–L4427 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | L4429–L4459 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | L3466–L3613 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | L4462–L4493 | `6/10` | **PARTIAL** | Covers 6/10 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | L4496–L4639 | `13/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | L4676–L4985 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | L4676–L4985 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | L7761–L8244 | `29/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | L5860–L6111 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | L6114–L6241 | `15/15` | **PARTIAL** | Fixed 8x8 monospace cell (`char_width` ignores glyph width) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | L5079–L5109 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | L5255–L5396 | `8/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | L5398–L5621 | `15/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | L4987–L5073 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | L5075–L5077 | `0/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | L5675–L5765 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | L5172–L5253 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | L5623–L5673 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | L5767–L5857 | `8/12` | **PARTIAL** | Covers 8/12 standard methods |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | L5111–L5169 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | L5398–L5621 | `12/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | L11483 (fallback) | `0/5` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | L11483 (fallback) | `0/9` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | L11483 (fallback) | `0/2` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | L4676–L4985 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | L6251–L7068 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | L6251–L7068 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | L7308–L7758 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | L7071–L7305 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | L9428–L9765 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | L9768–L9948 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | L9951–L9996 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | L9999–L10063 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | L9999–L10063 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | L4676–L4985 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | L8247–L8340 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | L8342–L8923 | `7/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | L8926–L8943 | `3/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | L8946–L9056 | `7/11` | **PARTIAL** | Covers 7/11 standard methods |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | L10156–L10167 | `1/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | L10156–L10167 | `0/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | L9059–L9181 | `4/4` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | L9183–L9342 | `14/16` | **PARTIAL** | MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | L9344–L9389 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | L9391–L9425 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | L10224–L10235, L10827–L11192 | `7/10` | **PARTIAL** | Z-buffer + perspective UV work; missing near-plane clipping & bilinear filter |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | L10237–L10242 | `1/1` | **STUB** | Returns empty `[World]` without parsing `.m3g` binary stream |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | L11451–L11481 (catch-all) | `0/12` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | L11451–L11481 (catch-all) | `0/13` | **STUB** | Falls through to generic M3G stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | L11431–L11448 | `1/10` | **PARTIAL** | Covers 1/10 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | L10244–L10307 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | L10244–L10307 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | L10451–L10520 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | L11451–L11481 (catch-all) | `0/10` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | L10309–L10449 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | L10522–L10581 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | L10583–L10661 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | L10663–L10706 | `1/2` | **PARTIAL** | Covers 1/2 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | L10663–L10706 | `2/3` | **PARTIAL** | Covers 2/3 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | L10796–L10825 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | L11451–L11481 (catch-all) | `0/5` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | L11451–L11481 (catch-all) | `0/7` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | L10760–L10794 | `9/13` | **PARTIAL** | Covers 9/13 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | L11451–L11481 (catch-all) | `0/8` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | L11451–L11481 (catch-all) | `0/6` | **MISSING** | No dedicated dispatch; caught by generic 3D stub |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | No | L10708–L10744 | `4/6` | **PARTIAL** | Covers 4/6 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | L10746–L10758 | `3/7` | **PARTIAL** | Covers 3/7 standard methods |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | L10170–L10222 | `7/9` | **REAL** | Implemented & backed by native state |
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
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Vector3D` | No | L11213–L11336 | `11/11` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/AffineTrans` | No | L11338–L11429 | `7/10` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Util3D` | No | L11195–L11211 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | L11483 (fallback) | `0/3` | **MISSING** | Not dispatched in NativeBridge |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | L11483 (fallback) | `0/15` | **MISSING** | Not dispatched in NativeBridge |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | L10066–L10122 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | L10066–L10122 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | L10066–L10122 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | L10125–L10153 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | L10125–L10153 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
