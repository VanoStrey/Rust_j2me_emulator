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
| CLDC 1.1 (`java.lang`) | `java/lang/Object` | Yes | L379–L544 | `8/8` | **REAL** | Monitor wait/notify + identity hash + equals |
| CLDC 1.1 (`java.lang`) | `java/lang/Class` | No | L676–L1006 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/System` | No | L304–L381 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Runtime` | No | L419–L437 | `4/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Thread` | No | L1056–L1363 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Throwable` | Yes | L1009–L1053 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/String` | No | L2306–L2928 | `24/24` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/StringBuffer` | No | L2931–L3301 | `13/14` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Math` | No | L1366–L1444 | `11/11` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Integer` | No | L3304–L3421 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Long` | No | L3423–L3494 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Float` | No | L3628–L3790 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Double` | No | L3792–L3955 | `10/10` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Boolean` | No | L3496–L3529 | `5/5` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Byte` | No | L3531–L3626 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Short` | No | L3531–L3626 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang`) | `java/lang/Character` | No | L3531–L3626 | `9/9` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.lang.ref`) | `java/lang/ref/WeakReference` | No | L14636–L14653 | `3/3` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStream` | Yes | L1455–L1594 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayInputStream` | No | L1455–L1594 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataInputStream` | No | L1597–L1806 | `18/18` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStream` | Yes | L1809–L2060 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/ByteArrayOutputStream` | No | L1809–L2060 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/DataOutputStream` | No | L1809–L2060 | `15/15` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/PrintStream` | No | L384–L416 | `7/7` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/Reader` | Yes | L2063–L2303 | `8/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/InputStreamReader` | Yes | L2063–L2303 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.io`) | `java/io/OutputStreamWriter` | No | L14655–L14746 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Vector` | No | L4252–L4671 | `22/22` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Stack` | Yes | L4252–L4671 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Hashtable` | No | L4674–L4878 | `12/12` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Enumeration` | No | L4881–L4938 | `2/2` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Random` | No | L4941–L5032 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Date` | No | L4051–L4089 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Calendar` | No | L3958–L4001 | `6/8` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimeZone` | No | L4004–L4048 | `6/6` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/Timer` | No | L5035–L5121 | `4/4` | **REAL** | Implemented & backed by native state |
| CLDC 1.1 (`java.util`) | `java/util/TimerTask` | No | L5123–L5163 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-177 (`java.security`) | `java/security/MessageDigest` | No | L4092–L4249 | `4/4` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`midlet`) | `javax/microedition/midlet/MIDlet` | Yes | L5166–L5208 | `7/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Display` | No | L5211–L5373 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Displayable` | Yes | L5410–L5779 | `10/10` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Canvas` | No | L5410–L5779 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Graphics` | No | L8807–L9392 | `31/31` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Image` | No | L6906–L7157 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Font` | No | L7160–L7287 | `15/15` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Command` | No | L5891–L5923 | `4/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Form` | Yes | L5985–L6131 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/List` | Yes | L6133–L6405 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Alert` | Yes | L5796–L5882 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/AlertType` | No | L5884–L5889 | `1/1` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextBox` | Yes | L6459–L6603 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/StringItem` | No | L6812–L6903 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ImageItem` | No | L6407–L6457 | `7/7` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/TextField` | No | L6605–L6749 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Gauge` | No | L5925–L5983 | `6/6` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/ChoiceGroup` | No | L6133–L6405 | `14/14` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/DateField` | No | L6775–L6809 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/CustomItem` | No | L14748–L14784 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Spacer` | No | L6751–L6773 | `2/2` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui`) | `javax/microedition/lcdui/Ticker` | No | L5781–L5794 | `3/3` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/GameCanvas` | No | L5410–L5779 | `5/5` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Layer` | Yes | L7297–L8114 | `9/9` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/Sprite` | No | L7297–L8114 | `17/17` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/TiledLayer` | No | L8354–L8804 | `13/13` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`lcdui.game`) | `javax/microedition/lcdui/game/LayerManager` | No | L8117–L8351 | `8/8` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordStore` | No | L10853–L11190 | `19/19` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`rms`) | `javax/microedition/rms/RecordEnumeration` | No | L11193–L11373 | `12/12` | **REAL** | Implemented & backed by native state |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/Connector` | No | L11376–L11434 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/HttpConnection` | No | L11437–L11501 | `17/18` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| MIDP 2.0 (`io` GCF) | `javax/microedition/io/SocketConnection` | No | L11437–L11501 | `9/9` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/FullCanvas` | Yes | L5410–L5779 | `5/5` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectUtils` | No | L9395–L9487 | `2/2` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DirectGraphics` | No | L9489–L10094 | `9/10` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/ui/DeviceControl` | No | L10097–L10115 | `4/4` | **REAL** | Implemented & backed by native state |
| Nokia UI (`com.nokia.mid`) | `com/nokia/mid/sound/Sound` | No | L10118–L10250 | `10/11` | **REAL** | Implemented & backed by native state |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Light` | No | L11764–L11777 | `2/2` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| Vendor (`Siemens`/`Motorola`) | `com/siemens/mp/game/Vibrator` | No | L11764–L11777 | `1/3` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-135 (`media`) | `javax/microedition/media/Manager` | No | L10431–L10569 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media`) | `javax/microedition/media/Player` | No | L10571–L10747 | `16/16` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/VolumeControl` | No | L10749–L10804 | `4/4` | **REAL** | Implemented & backed by native state |
| JSR-135 (`media.control`) | `javax/microedition/media/control/ToneControl` | No | L10806–L10850 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Graphics3D` | Yes | L12036–L12047, L13321–L13781 | `9/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Loader` | Yes | L12049–L12193 | `1/1` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Object3D` | Yes | L14020–L14333 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transformable` | No | L14020–L14333 | `12/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Node` | No | L14020–L14333 | `9/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Group` | No | L12195–L12269 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/World` | No | L12195–L12269 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Camera` | No | L12413–L12482 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Light` | No | L13150–L13228 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Transform` | No | L12271–L12411 | `11/11` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexArray` | No | L12484–L12543 | `5/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/VertexBuffer` | No | L12545–L12623 | `12/12` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/IndexBuffer` | No | L12625–L12725 | `2/2` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/TriangleStripArray` | No | L12625–L12725 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Mesh` | Yes | L13230–L13319 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/SkinnedMesh` | No | L11504–L11650, L14480–L14520 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/MorphingMesh` | No | L11504–L11650, L14404–L14478 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Sprite3D` | No | L11907–L11988 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Appearance` | No | L12835–L12911 | `13/13` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Material` | No | L13103–L13148 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/PolygonMode` | No | L12913–L12995 | `8/8` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/CompositingMode` | No | L12997–L13101 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Fog` | No | L14335–L14402 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Image2D` | No | L12727–L12765 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Texture2D` | No | L12767–L12833 | `7/7` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/Background` | No | L11780–L11905 | `9/9` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/RayIntersection` | Yes | L11990–L11999 | `10/10` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationController` | No | L11504–L11650, L14522–L14600 | `6/6` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/AnimationTrack` | No | L11504–L11650, L14602–L14633 | `5/5` | **REAL** | Implemented & backed by native state |
| JSR-184 (`m3g`) | `javax/microedition/m3g/KeyframeSequence` | No | L12001–L12034 | `5/5` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Graphics3D` | No | L14787–L14946 | `8/8` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Figure` | No | L14948–L14990 | `6/6` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/ActionTable` | No | L14992–L15057 | `4/4` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/FigureLayout` | No | L15059–L15113 | `6/6` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Effect3D` | No | L15115–L15161 | `5/5` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Texture` | No | L15163–L15175 | `2/2` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Light` | No | L15177–L15220 | `4/4` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Vector3D` | No | L13802–L13925 | `11/11` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/AffineTrans` | No | L13927–L14018 | `7/10` | **REAL** | Implemented & backed by native state |
| MascotCapsule v3 | `com/mascotcapsule/micro3d/v3/Util3D` | No | L13784–L13800 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileSystemRegistry` | No | L15223–L15238 | `3/3` | **REAL** | Implemented & backed by native state |
| JSR-75 (`io.file`) | `javax/microedition/io/file/FileConnection` | No | L15240–L15366 | `15/15` | **REAL** | Implemented & backed by native state |
| JSR-82 (`bluetooth`) | `javax/bluetooth/LocalDevice` | No | L11504–L11650 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/DiscoveryAgent` | No | L11504–L11650 | `5/5` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-82 (`bluetooth`) | `javax/bluetooth/RemoteDevice` | No | L11504–L11650 | `6/6` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/MessageConnection` | No | L11732–L11761 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |
| JSR-120 (`wma`) | `javax/wireless/messaging/TextMessage` | No | L11732–L11761 | `4/4` | **STUB** | Offline synthetic stub responses (no transport/bridge) |

---

## 4. Regeneration & Gate Command

```bash
# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:
python3 scripts/generate_spec_matrix.py

# Verify zero drift in CI / agent_check.sh:
python3 scripts/generate_spec_matrix.py --check
```
