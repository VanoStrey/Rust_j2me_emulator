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
| **Guest-Path `.unwrap()` in `interpreter.rs`** | `6` sites | `0` sites (`Result` propagation only) | BLOCKER (Stage 1) |
| **WASM C-ABI Pointer Hygiene** (`j2me-wasm/src/lib.rs`) | `71` exports (`12` ptr-taking; unvalidated: none) | `0` unvalidated raw pointer exports + `emu_set_sound` (`present`) | PASS |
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
| CLDC 1.1 (`java.lang`) | `java/lang/Object` | Yes | native_bridge.rs:L377–L379, inline_lang.rs:L21–L23 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Class` | No | cldc_core.rs:L498–L828 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/System` | No | cldc_core.rs:L50–L156, inline_lang.rs:L203–L231 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Runtime` | No | cldc_core.rs:L194–L212 | `4/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Thread` | No | cldc_core.rs:L878–L1223 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Throwable` | Yes | cldc_core.rs:L831–L875 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | cldc_lang.rs:L50–L715, inline_lang.rs:L94–L160 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | cldc_lang.rs:L718–L1190, inline_lang.rs:L62–L93 | `14/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | cldc_core.rs:L1226–L1304, inline_lang.rs:L24–L61 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | cldc_lang.rs:L1193–L1333, inline_lang.rs:L161–L202 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | cldc_lang.rs:L1335–L1430 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | cldc_lang.rs:L1564–L1726 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | cldc_lang.rs:L1728–L1891 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | cldc_lang.rs:L1432–L1465 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | cldc_lang.rs:L1467–L1562 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | cldc_lang.rs:L1467–L1562 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | cldc_lang.rs:L1467–L1562 | `9/9` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang.ref`) | `java/lang/ref/WeakReference` | No | cldc_lang.rs:L1895–L1912 | `3/3` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStream` | Yes | io.rs:L66–L252 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayInputStream` | No | inline_io.rs:L72–L99, io.rs:L66–L252 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataInputStream` | No | inline_io.rs:L16–L71, io.rs:L255–L465 | `18/18` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStream` | Yes | io.rs:L468–L734 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayOutputStream` | No | io.rs:L468–L734 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataOutputStream` | No | io.rs:L468–L734 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/PrintStream` | No | cldc_core.rs:L159–L191 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/Reader` | Yes | io.rs:L737–L1009 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStreamReader` | Yes | io.rs:L737–L1009 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStreamWriter` | No | io.rs:L1012–L1103 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | cldc_util.rs:L597–L1061, inline_lang.rs:L287–L298 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | cldc_util.rs:L597–L1061 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | cldc_util.rs:L1064–L1373 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | cldc_util.rs:L170–L240 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | cldc_util.rs:L1376–L1469 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | cldc_util.rs:L404–L434 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | cldc_util.rs:L242–L354 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | cldc_util.rs:L357–L401 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | cldc_util.rs:L1472–L1558 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | cldc_util.rs:L1560–L1600 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | cldc_util.rs:L437–L594 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | lcdui.rs:L50–L92 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | lcdui.rs:L95–L287 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | lcdui.rs:L324–L776 | `10/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | lcdui.rs:L324–L776 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | inline_lcdui.rs:L105–L127, lcdui_graphics.rs:L1651–L2268 | `31/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | native_bridge.rs:L524–L529, inline_lcdui.rs:L46–L71, inline_lcdui.rs:L105–L127, lcdui.rs:L1903–L2171 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | inline_lcdui.rs:L72–L104, inline_lcdui.rs:L105–L127, lcdui.rs:L2174–L2301 | `15/15` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | lcdui.rs:L888–L920 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | lcdui.rs:L982–L1128 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | lcdui.rs:L1130–L1402 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | lcdui.rs:L793–L879 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | lcdui.rs:L881–L886 | `1/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | lcdui.rs:L1456–L1600 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | lcdui.rs:L1809–L1900 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | lcdui.rs:L1404–L1454 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | lcdui.rs:L1602–L1746 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | lcdui.rs:L922–L980 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | lcdui.rs:L1130–L1402 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | lcdui.rs:L1772–L1806 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | lcdui.rs:L2304–L2340 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | lcdui.rs:L1748–L1770 | `2/2` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | lcdui.rs:L778–L791 | `3/3` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | lcdui.rs:L324–L776 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | inline_lcdui.rs:L105–L127, lcdui_graphics.rs:L65–L929 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | inline_lcdui.rs:L105–L127, lcdui_graphics.rs:L65–L929 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | inline_lcdui.rs:L105–L127, lcdui_graphics.rs:L1169–L1648 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | inline_lcdui.rs:L105–L127, lcdui_graphics.rs:L932–L1166 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | rms_io_extra.rs:L73–L499 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | rms_io_extra.rs:L502–L682 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | rms_io_extra.rs:L685–L749 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | rms_io_extra.rs:L764–L841 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | rms_io_extra.rs:L764–L841 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | lcdui.rs:L324–L776 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | inline_lcdui.rs:L31–L45, vendor_media.rs:L50–L153 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | inline_lcdui.rs:L105–L127, vendor_media.rs:L155–L760 | `9/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | vendor_media.rs:L763–L781 | `4/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | vendor_media.rs:L784–L923 | `11/11` | **REAL** | Implemented & backed by native state |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | rms_io_extra.rs:L1127–L1168 | `2/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | rms_io_extra.rs:L1127–L1168 | `1/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | vendor_media.rs:L1531–L1674 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | inline_media.rs:L17–L23, vendor_media.rs:L1676–L1878 | `16/16` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | vendor_media.rs:L1880–L1935 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | vendor_media.rs:L1937–L1983 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | render_pipeline.rs:L28–L39, render_pipeline.rs:L41–L665 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | loader.rs:L143–L432 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | node_transform.rs:L119–L502 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | node_transform.rs:L119–L502 | `13/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | node_transform.rs:L119–L502 | `9/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | scene_graph.rs:L285–L375 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | scene_graph.rs:L285–L375 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | scene_graph.rs:L519–L588 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | material_texture.rs:L715–L793 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | scene_graph.rs:L377–L517 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | material_texture.rs:L29–L88 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | material_texture.rs:L90–L168 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | material_texture.rs:L170–L270 | `2/2` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | material_texture.rs:L170–L270 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | node_transform.rs:L28–L117 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | node_transform.rs:L580–L620, rms_io_extra.rs:L844–L990 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | node_transform.rs:L504–L578, rms_io_extra.rs:L844–L990 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | scene_graph.rs:L156–L237 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | material_texture.rs:L380–L456 | `13/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | material_texture.rs:L668–L713 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | material_texture.rs:L458–L540 | `8/8` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | material_texture.rs:L542–L666 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | scene_graph.rs:L590–L657 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | Yes | material_texture.rs:L272–L310 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | material_texture.rs:L312–L378 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | scene_graph.rs:L29–L154 | `9/9` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/RayIntersection` | Yes | scene_graph.rs:L239–L248 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationController` | No | scene_graph.rs:L659–L737, rms_io_extra.rs:L844–L990 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationTrack` | No | scene_graph.rs:L739–L770, rms_io_extra.rs:L844–L990 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/KeyframeSequence` | No | scene_graph.rs:L250–L283 | `5/5` | **REAL** | Implemented & backed by native state |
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
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | io.rs:L1107–L1122 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | io.rs:L1124–L1250 | `15/15` | **REAL** | Implemented & backed by native state |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | rms_io_extra.rs:L844–L990 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | rms_io_extra.rs:L844–L990 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | rms_io_extra.rs:L844–L990 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | rms_io_extra.rs:L1095–L1124 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | rms_io_extra.rs:L1095–L1124 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
