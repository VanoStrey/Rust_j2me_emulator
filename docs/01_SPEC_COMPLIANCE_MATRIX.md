# 01. Specification Compliance Matrix (Programmatic Source Inventory)

> [!IMPORTANT]
> **Auto-Generated Canonical Artifact — DO NOT HAND-EDIT.**
> Generated deterministically from `crates/j2me-core`, `crates/j2me-stdlib`, and `crates/j2me-wasm` via `python3 scripts/generate_spec_matrix.py`.
> Verified on every check run via `python3 scripts/generate_spec_matrix.py --check` in `./scripts/agent_check.sh`.

## 1. Executive Telemetry Snapshot

| Subsystem Metric | Live Code Value | Omega Target | Status |
|---|---|---|---|
| **Target Profile Classes Audited** | `129` classes (`REAL`: `118`, `PARTIAL`: `0`, `STUB`: `11`, `MISSING`: `0`) | `REAL` on JP-8 + Nokia S40/S60 (`0 STUB` fallbacks) | IN PROGRESS |
| **JVM Bytecode Opcodes Decoded** (`instruction.rs`) | `201` opcodes; unknown -> `DecodeError` | All CLDC 1.1 opcodes; unknown -> `VerifyError`/`VirtualMachineError` | PASS |
| **Guest-Path `.unwrap()` in `interpreter.rs`** | `0` sites | `0` sites (`Result` propagation only) | PASS |
| **WASM C-ABI Pointer Hygiene** (`j2me-wasm/src/lib.rs`) | `67` exports (`12` ptr-taking; unvalidated: none) | `0` unvalidated raw pointer exports + `emu_set_sound` (`present`) | PASS |
| **GC Native Peer Root Discipline** (`emulator.rs`) | Weak native peer maps / `displayable_commands` rooted=`True` | Weak peer maps retained post-mark + strong active callback roots | PASS: exact trace & weak peer retention |

---

## 2. Domain Summary (Sony Ericsson JP-8 + Nokia S40/S60)

| JSR / Domain | Total Classes | `REAL` | `PARTIAL` | `STUB` | `MISSING` |
|---|---:|---:|---:|---:|---:|
| CLDC 1.1 (`java.lang`) | 17 | 17 | 0 | 0 | 0 |
| CLDC 1.1 (`java.lang.ref`) | 1 | 1 | 0 | 0 | 0 |
| CLDC 1.1 (`java.io`) | 10 | 10 | 0 | 0 | 0 |
| CLDC 1.1 (`java.util`) | 10 | 10 | 0 | 0 | 0 |
| JSR-177 (`java.security`) | 1 | 1 | 0 | 0 | 0 |
| MIDP 2.0 (`midlet`) | 1 | 1 | 0 | 0 | 0 |
| MIDP 2.0 (`lcdui`) | 21 | 20 | 0 | 1 | 0 |
| MIDP 2.0 (`lcdui.game`) | 5 | 5 | 0 | 0 | 0 |
| MIDP 2.0 (`rms`) | 2 | 2 | 0 | 0 | 0 |
| MIDP 2.0 (`io` GCF) | 3 | 0 | 0 | 3 | 0 |
| Nokia UI (`com.nokia.mid`) | 5 | 5 | 0 | 0 | 0 |
| Vendor (`Siemens`/`Motorola`) | 2 | 0 | 0 | 2 | 0 |
| JSR-135 (`media`) | 2 | 2 | 0 | 0 | 0 |
| JSR-135 (`media.control`) | 2 | 2 | 0 | 0 | 0 |
| JSR-184 (`m3g`) | 30 | 30 | 0 | 0 | 0 |
| MascotCapsule v3 | 10 | 10 | 0 | 0 | 0 |
| JSR-75 (`io.file`) | 2 | 2 | 0 | 0 | 0 |
| JSR-82 (`bluetooth`) | 3 | 0 | 0 | 3 | 0 |
| JSR-120 (`wma`) | 2 | 0 | 0 | 2 | 0 |
| **TOTAL** | **129** | **118** | **0** | **11** | **0** |

### Status Definitions
- **`REAL`**: Backed by genuine VM/native state, graphics rasterization, audio synthesis, or persistence with `>= 70%` standard method coverage and no silent semantic falsification.
- **`PARTIAL`**: Core paths work in real games, but specific contract gaps remain (e.g., `Class.forName` missing `ClassNotFoundException`, monospace `Font` metrics, procedural MIDI instead of GM Wavetable, `Graphics3D` missing near-plane clipping).
- **`STUB`**: Matched in `NativeBridge` (or generic 3D catch-all) returning synthetic constants, empty streams, or empty scene objects (`Loader.load`) without real execution.
- **`MISSING`**: No dedicated class handler in `NativeBridge`; falls through to generic stub fallback (or throws `ClassNotFoundException` once `strict_mode = true` is enforced in Stage 2).

---

## 3. Class-by-Class Compliance Matrix

| Domain | Class (`internal/Name`) | Hierarchy Registered | `native_bridge.rs` Lines | Method Coverage | Status | Code-Grounded Audit Note |
|---|---|:---:|---|---:|:---:|---|
| CLDC 1.1 (`java.lang`) | `java/lang/Object` | Yes | native_bridge.rs:L395–L397 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Class` | No | cldc_core.rs:L498–L828 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/System` | No | native_bridge.rs:L327–L355, cldc_core.rs:L50–L156 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Runtime` | No | cldc_core.rs:L194–L212 | `4/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Thread` | No | cldc_core.rs:L878–L1223 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Throwable` | Yes | cldc_core.rs:L831–L875 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | cldc_lang.rs:L50–L715 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | cldc_lang.rs:L718–L1190 | `14/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | cldc_core.rs:L1226–L1304 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | cldc_lang.rs:L1193–L1333 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | cldc_lang.rs:L1335–L1430 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | cldc_lang.rs:L1564–L1726 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | cldc_lang.rs:L1728–L1891 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | cldc_lang.rs:L1432–L1465 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | cldc_lang.rs:L1467–L1562 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | cldc_lang.rs:L1467–L1562 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | cldc_lang.rs:L1467–L1562 | `9/9` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang.ref`) | `java/lang/ref/WeakReference` | No | cldc_lang.rs:L1895–L1912 | `3/3` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStream` | Yes | io.rs:L66–L252 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayInputStream` | No | io.rs:L66–L252 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataInputStream` | No | io.rs:L255–L490 | `18/18` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStream` | Yes | io.rs:L493–L759 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayOutputStream` | No | io.rs:L493–L759 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataOutputStream` | No | io.rs:L493–L759 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/PrintStream` | No | cldc_core.rs:L159–L191 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/Reader` | Yes | io.rs:L762–L1034 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStreamReader` | Yes | io.rs:L762–L1034 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStreamWriter` | No | io.rs:L1037–L1128 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | cldc_util.rs:L546–L1010 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | cldc_util.rs:L546–L1010 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | cldc_util.rs:L1013–L1322 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | cldc_util.rs:L170–L240 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | cldc_util.rs:L1325–L1418 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | cldc_util.rs:L353–L383 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | cldc_util.rs:L242–L303 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | cldc_util.rs:L306–L350 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | cldc_util.rs:L1421–L1507 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | cldc_util.rs:L1509–L1549 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | cldc_util.rs:L386–L543 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | lcdui.rs:L50–L92 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | lcdui.rs:L95–L267 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | lcdui.rs:L304–L756 | `10/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | lcdui.rs:L304–L756 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | native_bridge.rs:L356–L378, lcdui_graphics.rs:L1641–L2258 | `31/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | native_bridge.rs:L356–L378, lcdui.rs:L1883–L2144 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | native_bridge.rs:L356–L378, lcdui.rs:L2147–L2274 | `15/15` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | lcdui.rs:L868–L900 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | lcdui.rs:L962–L1108 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | lcdui.rs:L1110–L1382 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | lcdui.rs:L773–L859 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | lcdui.rs:L861–L866 | `1/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | lcdui.rs:L1436–L1580 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | lcdui.rs:L1789–L1880 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | lcdui.rs:L1384–L1434 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | lcdui.rs:L1582–L1726 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | lcdui.rs:L902–L960 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | lcdui.rs:L1110–L1382 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | lcdui.rs:L1752–L1786 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | lcdui.rs:L2277–L2313 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | lcdui.rs:L1728–L1750 | `2/2` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | lcdui.rs:L758–L771 | `3/3` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | lcdui.rs:L304–L756 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | native_bridge.rs:L356–L378, lcdui_graphics.rs:L55–L919 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | native_bridge.rs:L356–L378, lcdui_graphics.rs:L55–L919 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | native_bridge.rs:L356–L378, lcdui_graphics.rs:L1159–L1638 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | native_bridge.rs:L356–L378, lcdui_graphics.rs:L922–L1156 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | rms_io_extra.rs:L73–L468 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | rms_io_extra.rs:L471–L651 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | rms_io_extra.rs:L654–L718 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | rms_io_extra.rs:L733–L810 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | rms_io_extra.rs:L733–L810 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | lcdui.rs:L304–L756 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | vendor_media.rs:L50–L142 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | native_bridge.rs:L356–L378, vendor_media.rs:L144–L749 | `9/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | vendor_media.rs:L752–L770 | `4/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | vendor_media.rs:L773–L909 | `11/11` | **REAL** | Implemented & backed by native state |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | rms_io_extra.rs:L1073–L1086 | `2/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | rms_io_extra.rs:L1073–L1086 | `1/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | vendor_media.rs:L1412–L1555 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | vendor_media.rs:L1557–L1758 | `16/16` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | vendor_media.rs:L1760–L1815 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | vendor_media.rs:L1817–L1861 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | m3g.rs:L632–L643, m3g.rs:L3030–L3634 | `9/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | m3g.rs:L645–L1866 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | m3g.rs:L3638–L4021 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | m3g.rs:L3638–L4021 | `13/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | m3g.rs:L3638–L4021 | `9/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | m3g.rs:L1868–L1958 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | m3g.rs:L1868–L1958 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | m3g.rs:L2102–L2171 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | m3g.rs:L2859–L2937 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | m3g.rs:L1960–L2100 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | m3g.rs:L2173–L2232 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | m3g.rs:L2234–L2312 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | m3g.rs:L2314–L2414 | `2/2` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | m3g.rs:L2314–L2414 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | m3g.rs:L2939–L3028 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | m3g.rs:L4168–L4208, rms_io_extra.rs:L813–L959 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | m3g.rs:L4092–L4166, rms_io_extra.rs:L813–L959 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | m3g.rs:L503–L584 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | m3g.rs:L2524–L2600 | `13/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | m3g.rs:L2812–L2857 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | m3g.rs:L2602–L2684 | `8/8` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | m3g.rs:L2686–L2810 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | m3g.rs:L4023–L4090 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | Yes | m3g.rs:L2416–L2454 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | m3g.rs:L2456–L2522 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | m3g.rs:L376–L501 | `9/9` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/RayIntersection` | Yes | m3g.rs:L586–L595 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationController` | No | m3g.rs:L4210–L4288, rms_io_extra.rs:L813–L959 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationTrack` | No | m3g.rs:L4290–L4321, rms_io_extra.rs:L813–L959 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/KeyframeSequence` | No | m3g.rs:L597–L630 | `5/5` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Graphics3D` | No | mascot.rs:L287–L446 | `8/8` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Figure` | No | mascot.rs:L448–L490 | `6/6` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/ActionTable` | No | mascot.rs:L492–L557 | `4/4` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/FigureLayout` | No | mascot.rs:L559–L613 | `6/6` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Effect3D` | No | mascot.rs:L615–L661 | `5/5` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Texture` | No | mascot.rs:L663–L675 | `2/2` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Light` | No | mascot.rs:L677–L720 | `4/4` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Vector3D` | No | mascot.rs:L68–L191 | `11/11` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/AffineTrans` | No | mascot.rs:L193–L284 | `7/10` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Util3D` | No | mascot.rs:L50–L66 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | io.rs:L1132–L1147 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | io.rs:L1149–L1275 | `15/15` | **REAL** | Implemented & backed by native state |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | rms_io_extra.rs:L813–L959 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | rms_io_extra.rs:L813–L959 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | rms_io_extra.rs:L813–L959 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | rms_io_extra.rs:L1041–L1070 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | rms_io_extra.rs:L1041–L1070 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
