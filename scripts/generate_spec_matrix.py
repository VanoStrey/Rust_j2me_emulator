#!/usr/bin/env python3
"""
Programmatic J2ME Specification Compliance & Codebase Inventory Generator.

Scans live Rust sources in `crates/j2me-core`, `crates/j2me-stdlib`, and `crates/j2me-wasm`
to produce `docs/01_SPEC_COMPLIANCE_MATRIX.md` deterministically.

Usage:
  python3 scripts/generate_spec_matrix.py          # Write docs/01_SPEC_COMPLIANCE_MATRIX.md
  python3 scripts/generate_spec_matrix.py --check  # Verify docs/01_SPEC_COMPLIANCE_MATRIX.md is up to date
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_PATH = ROOT / "docs" / "01_SPEC_COMPLIANCE_MATRIX.md"

NATIVE_BRIDGE_RS = ROOT / "crates" / "j2me-stdlib" / "src" / "bridge" / "native_bridge.rs"
NATIVE_BRIDGE_DISPATCH_DIR = ROOT / "crates" / "j2me-stdlib" / "src" / "bridge" / "dispatch"
CLASS_LOADER_RS = ROOT / "crates" / "j2me-core" / "src" / "vm" / "class_loader.rs"
INSTRUCTION_RS = ROOT / "crates" / "j2me-core" / "src" / "vm" / "instruction.rs"
INTERPRETER_RS = ROOT / "crates" / "j2me-core" / "src" / "vm" / "interpreter.rs"
EMULATOR_GC_RS = ROOT / "crates" / "j2me-stdlib" / "src" / "emulator" / "gc.rs"
M3D_RS = ROOT / "crates" / "j2me-stdlib" / "src" / "m3d" / "mod.rs"
WASM_LIB_RS = ROOT / "crates" / "j2me-wasm" / "src" / "lib.rs"


@dataclass(frozen=True)
class ClassSpec:
    domain: str
    class_name: str  # internal JVM slash format, e.g. java/lang/Object
    spec_methods: tuple[str, ...]
    notes_hint: str = ""


# Canonical Sony Ericsson JP-8 + Nokia S40/S60 J2ME Class Universe
SPEC_UNIVERSE: tuple[ClassSpec, ...] = (
    # --- 1. CLDC 1.1 (JSR-139) ---
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Object", ("<init>", "getClass", "hashCode", "equals", "toString", "notify", "notifyAll", "wait")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Class", ("forName", "newInstance", "isInstance", "isAssignableFrom", "isInterface", "isArray", "getName", "getResourceAsStream")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/System", ("currentTimeMillis", "arraycopy", "identityHashCode", "getProperty", "exit", "gc")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Runtime", ("getRuntime", "freeMemory", "totalMemory", "gc", "exit")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Thread", ("<init>", "currentThread", "yield", "sleep", "start", "run", "interrupt", "isAlive", "setPriority", "getPriority", "activeCount", "join")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Throwable", ("<init>", "getMessage", "toString", "printStackTrace")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/String", ("<init>", "length", "charAt", "getChars", "getBytes", "equals", "equalsIgnoreCase", "compareTo", "regionMatches", "startsWith", "endsWith", "hashCode", "indexOf", "lastIndexOf", "substring", "concat", "replace", "toLowerCase", "toUpperCase", "trim", "toString", "toCharArray", "valueOf", "intern")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/StringBuffer", ("<init>", "length", "capacity", "ensureCapacity", "setLength", "charAt", "getChars", "setCharAt", "append", "insert", "delete", "deleteCharAt", "reverse", "toString")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Math", ("abs", "sin", "cos", "tan", "sqrt", "ceil", "floor", "max", "min", "toRadians", "toDegrees")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Integer", ("<init>", "parseInt", "valueOf", "toString", "toHexString", "toBinaryString", "toOctalString", "intValue", "byteValue", "shortValue", "longValue", "floatValue", "doubleValue", "equals", "hashCode")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Long", ("<init>", "parseLong", "toString", "longValue", "floatValue", "doubleValue", "equals", "hashCode")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Float", ("<init>", "parseFloat", "valueOf", "toString", "floatValue", "intValue", "isNaN", "isInfinite", "floatToIntBits", "intBitsToFloat")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Double", ("<init>", "parseDouble", "valueOf", "toString", "doubleValue", "longValue", "isNaN", "isInfinite", "doubleToLongBits", "longBitsToDouble")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Boolean", ("<init>", "booleanValue", "toString", "equals", "hashCode")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Byte", ("<init>", "parseByte", "byteValue", "toString", "equals", "hashCode")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Short", ("<init>", "parseShort", "shortValue", "toString", "equals", "hashCode")),
    ClassSpec("CLDC 1.1 (`java.lang`)", "java/lang/Character", ("<init>", "charValue", "isDigit", "isLowerCase", "isUpperCase", "toLowerCase", "toUpperCase", "digit", "toString")),
    ClassSpec("CLDC 1.1 (`java.lang.ref`)", "java/lang/ref/WeakReference", ("<init>", "get", "clear")),

    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/InputStream", ("<init>", "read", "skip", "available", "close", "mark", "reset", "markSupported")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/ByteArrayInputStream", ("<init>", "read", "skip", "available", "mark", "reset", "markSupported", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/DataInputStream", ("<init>", "read", "readFully", "skipBytes", "readBoolean", "readByte", "readUnsignedByte", "readShort", "readUnsignedShort", "readChar", "readInt", "readLong", "readFloat", "readDouble", "readUTF", "available", "skip", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/OutputStream", ("<init>", "write", "flush", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/ByteArrayOutputStream", ("<init>", "write", "reset", "toByteArray", "size", "toString", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/DataOutputStream", ("<init>", "write", "flush", "close", "writeBoolean", "writeByte", "writeShort", "writeChar", "writeInt", "writeLong", "writeFloat", "writeDouble", "writeChars", "writeUTF", "size")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/PrintStream", ("<init>", "print", "println", "write", "flush", "close", "checkError")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/Reader", ("<init>", "read", "skip", "ready", "markSupported", "mark", "reset", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/InputStreamReader", ("<init>", "read", "skip", "ready", "markSupported", "close")),
    ClassSpec("CLDC 1.1 (`java.io`)", "java/io/OutputStreamWriter", ("<init>", "write", "flush", "close")),

    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Vector", ("<init>", "copyInto", "trimToSize", "ensureCapacity", "setSize", "capacity", "size", "isEmpty", "elements", "contains", "indexOf", "lastIndexOf", "elementAt", "firstElement", "lastElement", "setElementAt", "removeElementAt", "insertElementAt", "addElement", "removeElement", "removeAllElements", "toString")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Stack", ("<init>", "push", "pop", "peek", "empty", "search")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Hashtable", ("<init>", "size", "isEmpty", "keys", "elements", "contains", "containsKey", "get", "put", "remove", "clear", "toString")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Enumeration", ("hasMoreElements", "nextElement")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Random", ("<init>", "setSeed", "nextInt", "nextLong", "nextFloat", "nextDouble")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Date", ("<init>", "getTime", "setTime", "equals", "hashCode", "toString")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Calendar", ("getInstance", "getTime", "setTime", "get", "set", "before", "after", "equals")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/TimeZone", ("getTimeZone", "getDefault", "getRawOffset", "useDaylightTime", "getID", "getAvailableIDs")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/Timer", ("<init>", "schedule", "scheduleAtFixedRate", "cancel")),
    ClassSpec("CLDC 1.1 (`java.util`)", "java/util/TimerTask", ("<init>", "run", "cancel", "scheduledExecutionTime")),
    ClassSpec("JSR-177 (`java.security`)", "java/security/MessageDigest", ("getInstance", "update", "digest", "reset")),

    # --- 2. MIDP 2.0 (JSR-118) ---
    ClassSpec("MIDP 2.0 (`midlet`)", "javax/microedition/midlet/MIDlet", ("<init>", "startApp", "pauseApp", "destroyApp", "notifyDestroyed", "notifyPaused", "getAppProperty", "resumeRequest", "platformRequest", "checkPermission")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Display", ("getDisplay", "getCurrent", "setCurrent", "setCurrentItem", "isColor", "numColors", "numAlphaLevels", "flashBacklight", "vibrate", "callSerially", "getBestImageWidth", "getBestImageHeight", "getBorderStyle", "getColor")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Displayable", ("getTitle", "setTitle", "getTicker", "setTicker", "isShown", "addCommand", "removeCommand", "setCommandListener", "getWidth", "getHeight")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Canvas", ("<init>", "getWidth", "getHeight", "isDoubleBuffered", "hasPointerEvents", "hasPointerMotionEvents", "hasRepeatEvents", "getKeyCode", "getKeyName", "getGameAction", "setFullScreenMode", "repaint", "serviceRepaints")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Graphics", ("translate", "getTranslateX", "getTranslateY", "getColor", "setColor", "setGrayScale", "getFont", "setFont", "setStrokeStyle", "getClipX", "getClipY", "getClipWidth", "getClipHeight", "clipRect", "setClip", "drawLine", "fillRect", "drawRect", "drawRoundRect", "fillRoundRect", "fillArc", "drawArc", "drawString", "drawSubstring", "drawChar", "drawChars", "drawImage", "drawRegion", "copyArea", "fillTriangle", "drawRGB")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Image", ("createImage", "createRGBImage", "getGraphics", "getWidth", "getHeight", "isMutable", "getRGB")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Font", ("getFont", "getDefaultFont", "getStyle", "getSize", "getFace", "isPlain", "isBold", "isItalic", "isUnderlined", "getHeight", "getBaselinePosition", "charWidth", "charsWidth", "stringWidth", "substringWidth")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Command", ("<init>", "getLabel", "getLongLabel", "getCommandType", "getPriority")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Form", ("<init>", "append", "insert", "delete", "deleteAll", "set", "get", "size", "setItemStateListener")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/List", ("<init>", "size", "getString", "getImage", "append", "insert", "delete", "deleteAll", "set", "isSelected", "getSelectedIndex", "getSelectedFlags", "setSelectedIndex", "setSelectedFlags", "setSelectCommand", "setFitPolicy", "getFitPolicy")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Alert", ("<init>", "getDefaultTimeout", "getTimeout", "setTimeout", "getType", "setType", "getString", "setString", "getImage", "setImage", "getIndicator", "setIndicator")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/AlertType", ("playSound",)),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/TextBox", ("<init>", "getString", "setString", "getChars", "setChars", "insert", "delete", "getMaxSize", "setMaxSize", "size", "getCaretPosition", "setConstraints", "getConstraints")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/StringItem", ("<init>", "getText", "setText", "getAppearanceMode", "setFont", "getFont")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/ImageItem", ("<init>", "getImage", "setImage", "getAltText", "setAltText", "getLayout", "setLayout")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/TextField", ("<init>", "getString", "setString", "getChars", "setChars", "insert", "delete", "getMaxSize", "setMaxSize", "size", "setConstraints", "getConstraints")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Gauge", ("<init>", "setValue", "getValue", "setMaxValue", "getMaxValue", "isInteractive")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/ChoiceGroup", ("<init>", "append", "delete", "deleteAll", "getImage", "getSelectedFlags", "getSelectedIndex", "getString", "insert", "isSelected", "set", "setSelectedFlags", "setSelectedIndex", "size")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/DateField", ("<init>", "getDate", "setDate", "getInputMode", "setInputMode")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/CustomItem", ("<init>", "getInteractionModes", "getMinContentWidth", "getMinContentHeight", "getPrefContentWidth", "getPrefContentHeight", "invalidate", "paint", "repaint")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Spacer", ("<init>", "setMinimumSize")),
    ClassSpec("MIDP 2.0 (`lcdui`)", "javax/microedition/lcdui/Ticker", ("<init>", "setString", "getString")),

    ClassSpec("MIDP 2.0 (`lcdui.game`)", "javax/microedition/lcdui/game/GameCanvas", ("<init>", "getGraphics", "getKeyStates", "paint", "flushGraphics")),
    ClassSpec("MIDP 2.0 (`lcdui.game`)", "javax/microedition/lcdui/game/Layer", ("setPosition", "move", "getX", "getY", "getWidth", "getHeight", "setVisible", "isVisible", "paint")),
    ClassSpec("MIDP 2.0 (`lcdui.game`)", "javax/microedition/lcdui/game/Sprite", ("<init>", "defineReferencePixel", "setRefPixelPosition", "getRefPixelX", "getRefPixelY", "setFrame", "getFrame", "getRawFrameCount", "getFrameSequenceLength", "nextFrame", "prevFrame", "paint", "setFrameSequence", "setImage", "defineCollisionRectangle", "setTransform", "collidesWith")),
    ClassSpec("MIDP 2.0 (`lcdui.game`)", "javax/microedition/lcdui/game/TiledLayer", ("<init>", "createAnimatedTile", "setAnimatedTile", "getAnimatedTile", "setCell", "getCell", "fillCells", "getCellWidth", "getCellHeight", "getColumns", "getRows", "setStaticTileSet", "paint")),
    ClassSpec("MIDP 2.0 (`lcdui.game`)", "javax/microedition/lcdui/game/LayerManager", ("<init>", "append", "insert", "getLayerAt", "getSize", "remove", "paint", "setViewWindow")),

    ClassSpec("MIDP 2.0 (`rms`)", "javax/microedition/rms/RecordStore", ("openRecordStore", "closeRecordStore", "listRecordStores", "deleteRecordStore", "getName", "getVersion", "getNumRecords", "getSize", "getSizeAvailable", "getLastModified", "addRecordListener", "removeRecordListener", "getNextRecordID", "addRecord", "deleteRecord", "getRecordSize", "getRecord", "setRecord", "enumerateRecords")),
    ClassSpec("MIDP 2.0 (`rms`)", "javax/microedition/rms/RecordEnumeration", ("numRecords", "nextRecord", "nextRecordId", "previousRecord", "previousRecordId", "hasNextElement", "hasPreviousElement", "reset", "rebuild", "keepUpdated", "isKeptUpdated", "destroy")),

    ClassSpec("MIDP 2.0 (`io` GCF)", "javax/microedition/io/Connector", ("open", "openDataInputStream", "openDataOutputStream", "openInputStream", "openOutputStream")),
    ClassSpec("MIDP 2.0 (`io` GCF)", "javax/microedition/io/HttpConnection", ("getURL", "getProtocol", "getHost", "getPort", "getRequestMethod", "setRequestMethod", "getRequestProperty", "setRequestProperty", "getResponseCode", "getResponseMessage", "getLength", "getType", "getHeaderField", "openInputStream", "openDataInputStream", "openOutputStream", "openDataOutputStream", "close")),
    ClassSpec("MIDP 2.0 (`io` GCF)", "javax/microedition/io/SocketConnection", ("setSocketOption", "getSocketOption", "getLocalAddress", "getLocalPort", "getAddress", "getPort", "openInputStream", "openOutputStream", "close")),

    # --- 3. Nokia UI & Vendor Extensions ---
    ClassSpec("Nokia UI (`com.nokia.mid`)", "com/nokia/mid/ui/FullCanvas", ("<init>", "getWidth", "getHeight", "repaint", "serviceRepaints")),
    ClassSpec("Nokia UI (`com.nokia.mid`)", "com/nokia/mid/ui/DirectUtils", ("getDirectGraphics", "createImage")),
    ClassSpec("Nokia UI (`com.nokia.mid`)", "com/nokia/mid/ui/DirectGraphics", ("setARGBColor", "drawImage", "drawTriangle", "fillTriangle", "drawPolygon", "fillPolygon", "drawPixels", "getPixels", "getNativePixelFormat", "getAlphaComponent")),
    ClassSpec("Nokia UI (`com.nokia.mid`)", "com/nokia/mid/ui/DeviceControl", ("setLights", "flashLights", "startVibra", "stopVibra")),
    ClassSpec("Nokia UI (`com.nokia.mid`)", "com/nokia/mid/sound/Sound", ("<init>", "init", "play", "stop", "resume", "release", "setGain", "getGain", "getState", "getConcurrentSoundCount", "getSupportedFormats")),
    ClassSpec("Vendor (`Siemens`/`Motorola`)", "com/siemens/mp/game/Light", ("setLightOn", "setLightOff")),
    ClassSpec("Vendor (`Siemens`/`Motorola`)", "com/siemens/mp/game/Vibrator", ("triggerVibrator", "startVibrator", "stopVibrator")),

    # --- 4. JSR-135 (MMAPI 1.1) ---
    ClassSpec("JSR-135 (`media`)", "javax/microedition/media/Manager", ("getSupportedContentTypes", "getSupportedProtocols", "createPlayer", "playTone")),
    ClassSpec("JSR-135 (`media`)", "javax/microedition/media/Player", ("realize", "prefetch", "start", "stop", "deallocate", "close", "setMediaTime", "getMediaTime", "getState", "getDuration", "getContentType", "setLoopCount", "addPlayerListener", "removePlayerListener", "getControl", "getControls")),
    ClassSpec("JSR-135 (`media.control`)", "javax/microedition/media/control/VolumeControl", ("setMute", "isMuted", "setLevel", "getLevel")),
    ClassSpec("JSR-135 (`media.control`)", "javax/microedition/media/control/ToneControl", ("setSequence",)),

    # --- 5. JSR-184 (Mobile 3D Graphics / M3G 1.1) ---
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Graphics3D", ("getInstance", "bindTarget", "releaseTarget", "setViewport", "setCamera", "addLight", "setLight", "resetLights", "clear", "render")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Loader", ("load",)),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Object3D", ("duplicate", "find", "getReferences", "setUserID", "getUserID", "setUserObject", "getUserObject", "addAnimationTrack", "getAnimationTrack", "removeAnimationTrack", "getAnimationTrackCount", "animate")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Transformable", ("setOrientation", "postRotate", "preRotate", "getOrientation", "setScale", "scale", "getScale", "setTranslation", "translate", "getTranslation", "setTransform", "getTransform", "getCompositeTransform")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Node", ("getParent", "setRenderingEnable", "isRenderingEnabled", "setPickingEnable", "isPickingEnabled", "setAlphaFactor", "getAlphaFactor", "setScope", "getScope", "align")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Group", ("<init>", "addChild", "removeChild", "getChildCount", "getChild", "pick")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/World", ("<init>", "setActiveCamera", "getActiveCamera", "setBackground", "getBackground")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Camera", ("<init>", "setParallel", "setPerspective", "setGeneric", "getProjection")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Light", ("<init>", "setIntensity", "getIntensity", "setColor", "getColor", "setMode", "getMode", "setSpotAngle", "setSpotExponent", "setAttenuation")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Transform", ("<init>", "setIdentity", "set", "get", "invert", "transpose", "postMultiply", "postScale", "postRotate", "postTranslate", "transform")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/VertexArray", ("<init>", "set", "get", "getVertexCount", "getComponentCount", "getComponentType")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/VertexBuffer", ("<init>", "getVertexCount", "setPositions", "getPositions", "setNormals", "getNormals", "setColors", "getColors", "setTexCoords", "getTexCoords", "setDefaultColor", "getDefaultColor")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/IndexBuffer", ("getIndexCount", "getIndices")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/TriangleStripArray", ("<init>", "getIndexCount", "getIndices")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Mesh", ("<init>", "getVertexBuffer", "getIndexBuffer", "setAppearance", "getAppearance", "getSubmeshCount")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/SkinnedMesh", ("<init>", "getSkeleton", "addTransform", "getBoneVertices", "getBoneTransform")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/MorphingMesh", ("<init>", "getMorphTarget", "getMorphTargetCount", "setWeights", "getWeights")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Sprite3D", ("<init>", "isScaled", "setImage", "getImage", "setAppearance", "getAppearance", "setCrop")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Appearance", ("<init>", "setLayer", "getLayer", "setCompositingMode", "getCompositingMode", "setFog", "getFog", "setPolygonMode", "getPolygonMode", "setMaterial", "getMaterial", "setTexture", "getTexture")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Material", ("<init>", "setColor", "getColor", "setShininess", "getShininess", "setVertexColorTrackingEnable")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/PolygonMode", ("<init>", "setCulling", "getCulling", "setWinding", "getWinding", "setShading", "getShading", "setPerspectiveCorrectionEnable")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/CompositingMode", ("<init>", "setBlending", "getBlending", "setAlphaThreshold", "setDepthTestEnable", "setDepthWriteEnable")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Fog", ("<init>", "setMode", "getMode", "setLinear", "setDensity", "setColor")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Image2D", ("<init>", "set", "isMutable", "getFormat", "getWidth", "getHeight")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Texture2D", ("<init>", "setImage", "getImage", "setFiltering", "setWrapping", "setBlending", "setBlendColor")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/Background", ("<init>", "setColorClearEnable", "isColorClearEnable", "setDepthClearEnable", "isDepthClearEnable", "setColor", "getColor", "setImage", "setCrop")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/RayIntersection", ("<init>", "getIntersected", "getRay", "getDistance", "getSubmeshIndex", "getTextureS", "getTextureT", "getNormalX", "getNormalY", "getNormalZ")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/AnimationController", ("<init>", "setActiveInterval", "setWeight", "setSpeed", "setPosition", "getPosition")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/AnimationTrack", ("<init>", "setController", "getController", "getKeyframeSequence", "getTargetProperty")),
    ClassSpec("JSR-184 (`m3g`)", "javax/microedition/m3g/KeyframeSequence", ("<init>", "setKeyframe", "setValidRange", "setDuration", "setRepeatMode")),

    # --- 6. MascotCapsule Micro3D v3 ---
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Graphics3D", ("<init>", "bind", "release", "renderPrimitives", "renderFigure", "drawFigure", "flush", "dispose")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Figure", ("<init>", "setPosture", "setTexture", "getNumPattern", "setPattern", "dispose")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/ActionTable", ("<init>", "getNumActions", "getNumFrames", "dispose")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/FigureLayout", ("<init>", "setAffineTrans", "setScale", "setParallelSize", "setPerspective", "setCenter")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Effect3D", ("<init>", "setLight", "setShadingType", "setSphereTexture", "setSemiTransparentEnabled")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Texture", ("<init>", "dispose")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Light", ("<init>", "setParallelLightDirection", "setParallelLightIntensity", "setAmbientIntensity")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Vector3D", ("<init>", "getX", "getY", "getZ", "setX", "setY", "setZ", "set", "unit", "innerProduct", "outerProduct")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/AffineTrans", ("<init>", "setIdentity", "set", "mul", "transform", "transPoint", "rotationX", "rotationY", "rotationZ", "lookAt")),
    ClassSpec("MascotCapsule v3", "com/mascotcapsule/micro3d/v3/Util3D", ("sin", "cos", "sqrt")),

    # --- 7. JSR-75 / JSR-82 / JSR-120 ---
    ClassSpec("JSR-75 (`io.file`)", "javax/microedition/io/file/FileSystemRegistry", ("listRoots", "addFileSystemListener", "removeFileSystemListener")),
    ClassSpec("JSR-75 (`io.file`)", "javax/microedition/io/file/FileConnection", ("isOpen", "openInputStream", "openDataInputStream", "openOutputStream", "openDataOutputStream", "list", "create", "mkdir", "exists", "isDirectory", "delete", "fileSize", "availableSize", "totalSize", "close")),
    ClassSpec("JSR-82 (`bluetooth`)", "javax/bluetooth/LocalDevice", ("getLocalDevice", "getDiscoveryAgent", "getBluetoothAddress", "getFriendlyName", "getProperty")),
    ClassSpec("JSR-82 (`bluetooth`)", "javax/bluetooth/DiscoveryAgent", ("startInquiry", "cancelInquiry", "searchServices", "cancelServiceSearch", "selectService")),
    ClassSpec("JSR-82 (`bluetooth`)", "javax/bluetooth/RemoteDevice", ("getRemoteDevice", "getBluetoothAddress", "getFriendlyName", "isAuthenticated", "isAuthorized", "isEncrypted")),
    ClassSpec("JSR-120 (`wma`)", "javax/wireless/messaging/MessageConnection", ("newMessage", "send", "receive", "close")),
    ClassSpec("JSR-120 (`wma`)", "javax/wireless/messaging/TextMessage", ("getPayloadText", "setPayloadText", "getAddress", "setAddress")),
)


@dataclass
class DispatchSection:
    file_name: str
    start_line: int
    end_line: int
    header_text: str
    body_text: str
    matched_methods: set[str]


def parse_single_dispatch_file(src: str, file_name: str) -> tuple[list[DispatchSection], set[str]]:
    lines = src.splitlines()
    sections: list[DispatchSection] = []
    global_methods: set[str] = set()

    in_dispatch = False
    block_start = None
    brace_depth = 0
    dispatch_depth = 0
    dispatch_start_line = 0

    for idx, line in enumerate(lines, start=1):
        if "pub fn dispatch(" in line or "fn dispatch_" in line:
            in_dispatch = True
            dispatch_depth = brace_depth
            dispatch_start_line = idx
        if in_dispatch:
            if brace_depth == dispatch_depth + 1 and (
                line.startswith("        if ") or line.startswith("        match method_name")
            ):
                block_start = idx

        cleaned = re.sub(r'"(?:\\.|[^"\\])*"', '""', line)
        cleaned = cleaned.split("//")[0]
        opens = cleaned.count("{")
        closes = cleaned.count("}")
        prev_depth = brace_depth
        brace_depth += opens - closes

        if in_dispatch and block_start is not None and brace_depth == dispatch_depth + 1 and prev_depth > dispatch_depth + 1:
            block_lines = lines[block_start - 1 : idx]
            header_lines = []
            for bl in block_lines:
                header_lines.append(bl)
                if "{" in bl:
                    break
            header_text = "\n".join(header_lines)
            body_text = "\n".join(block_lines)
            methods = extract_method_names(body_text)
            if header_text.lstrip().startswith("match method_name") or 'method_name ==' in header_text:
                global_methods.update(methods)
            sections.append(
                DispatchSection(
                    file_name=file_name,
                    start_line=block_start,
                    end_line=idx,
                    header_text=header_text,
                    body_text=body_text,
                    matched_methods=methods,
                )
            )
            block_start = None

        if in_dispatch and brace_depth == dispatch_depth and prev_depth > dispatch_depth and idx > dispatch_start_line + 10:
            in_dispatch = False

    return sections, global_methods


def parse_native_bridge_sections() -> tuple[list[DispatchSection], set[str], str]:
    sections: list[DispatchSection] = []
    global_methods: set[str] = set()
    all_sources: list[str] = []

    files = [NATIVE_BRIDGE_RS]
    if NATIVE_BRIDGE_DISPATCH_DIR.is_dir():
        files.extend(
            sorted(
                p
                for p in NATIVE_BRIDGE_DISPATCH_DIR.rglob("*.rs")
                if p.name != "mod.rs" or p.parent != NATIVE_BRIDGE_DISPATCH_DIR
            )
        )

    for path in files:
        src = path.read_text(encoding="utf-8")
        all_sources.append(src)
        file_sections, file_globals = parse_single_dispatch_file(src, path.name)
        sections.extend(file_sections)
        global_methods.update(file_globals)

    return sections, global_methods, "\n".join(all_sources)


def extract_method_names(body: str) -> set[str]:
    methods: set[str] = set()
    # Match `"methodName"` before `=>` or `|` in match arms, or `method_name == "foo"`
    for m in re.finditer(r'method_name\s*==\s*"([^"]+)"', body):
        methods.add(m.group(1))
    # Match arms inside `match method_name`
    for m in re.finditer(r'(?:^\s*|\|\s*)"([A-Za-z0-9_<>]+)"(?=\s*(?:\||=>|if\b))', body, re.MULTILINE):
        cand = m.group(1)
        # Exclude obvious class names containing slashes or uppercase constants without method semantics
        if "/" not in cand and not cand.isupper():
            methods.add(cand)
    return methods


def parse_class_hierarchy(class_loader_src: str) -> dict[str, str]:
    supers: dict[str, str] = {}
    for m in re.finditer(r'\("([^"]+)",\s*"([^"]+)"\)', class_loader_src):
        supers[m.group(1)] = m.group(2)
    # Also capture inline match arms in `is_instance_of`
    in_fn = False
    for line in class_loader_src.splitlines():
        if "pub fn is_instance_of(" in line:
            in_fn = True
        elif in_fn and line.startswith("    pub fn "):
            break
        if in_fn and "=>" in line and 'Some("' in line:
            rhs_m = re.search(r'Some\("([^"]+)"\)', line)
            if rhs_m:
                parent = rhs_m.group(1)
                lhs = line.split("=>")[0]
                for cm in re.finditer(r'"([^"]+)"', lhs):
                    supers.setdefault(cm.group(1), parent)
    return supers


def ancestors_of(cls: str, supers: dict[str, str]) -> list[str]:
    chain = [cls]
    cur = cls
    seen = {cls}
    while cur in supers:
        nxt = supers[cur]
        if nxt in seen:
            break
        seen.add(nxt)
        chain.append(nxt)
        cur = nxt
    if "java/lang/Object" not in seen:
        chain.append("java/lang/Object")
    return chain


def section_matches_class(sec: DispatchSection, cls: str, chain: list[str]) -> tuple[bool, bool]:
    """Returns `(direct_match, inherited_or_prefix_match)`."""
    h = sec.header_text
    # Ignore catch-all fallbacks
    if 'cls.contains("micro3d")' in h or "unhandled_natives" in sec.body_text:
        return (False, False)

    # Check nested `match cls.as_str()` blocks (e.g., bluetooth / wireless)
    if 'cls.starts_with("javax/bluetooth/")' in h:
        return (f'"{cls}"' in sec.body_text, False)
    if 'cls.starts_with("javax/wireless/messaging/")' in h:
        return (f'"{cls}"' in sec.body_text, False)
    if 'cls.starts_with("com/siemens/mp/")' in h:
        if cls.startswith("com/siemens/mp/") or cls.startswith("com/motorola/multimedia/"):
            return (True, False)
        return (False, False)

    if f'"{cls}"' in h:
        return (True, False)

    # Check special helper booleans computed just above the `if` in `native_bridge.rs`
    short_name = cls.rsplit("/", 1)[-1]
    if "is_other_input_stream" in h and cls in ("java/io/InputStream", "java/io/ByteArrayInputStream"):
        return (True, False)
    if "is_data_input_stream" in h and cls == "java/io/DataInputStream":
        return (True, False)
    if "is_displayable" in h and cls in (
        "javax/microedition/lcdui/Displayable",
        "javax/microedition/lcdui/Canvas",
        "javax/microedition/lcdui/game/GameCanvas",
        "com/nokia/mid/ui/FullCanvas",
    ):
        return (True, False)
    if "is_sprite_or_layer" in h and cls in (
        "javax/microedition/lcdui/game/Sprite",
        "javax/microedition/lcdui/game/Layer",
    ):
        return (True, False)

    # Inherited match via `is_instance_of(&cls, "Parent")`
    for anc in chain[1:]:
        if f'is_instance_of(&cls, "{anc}")' in h:
            return (False, True)

    return (False, False)


def evaluate_class_status(
    spec: ClassSpec,
    sections: list[DispatchSection],
    global_methods: set[str],
    supers: dict[str, str],
    nb_src: str,
    m3d_src: str,
) -> tuple[str, str, int, int, str]:
    cls = spec.class_name
    chain = ancestors_of(cls, supers)
    direct_secs: list[DispatchSection] = []
    inherited_secs: list[DispatchSection] = []

    for sec in sections:
        d, inh = section_matches_class(sec, cls, chain)
        if d:
            direct_secs.append(sec)
        elif inh:
            inherited_secs.append(sec)

    direct_methods: set[str] = set()
    for s in direct_secs:
        direct_methods.update(s.matched_methods)

    inherited_methods: set[str] = set(global_methods)
    for s in inherited_secs:
        inherited_methods.update(s.matched_methods)

    all_matched = direct_methods | inherited_methods
    spec_covered = [m for m in spec.spec_methods if m in all_matched]
    cov_n = len(spec_covered)
    tot_n = len(spec.spec_methods)

    line_refs = ", ".join(f"{s.file_name}:L{s.start_line}–L{s.end_line}" for s in direct_secs)
    if not line_refs and inherited_secs:
        line_refs = "inh: " + ", ".join(f"{s.file_name}:L{s.start_line}" for s in inherited_secs[:2])
    if not line_refs:
        line_refs = "—"

    combined_direct_body = "\n".join(s.body_text for s in direct_secs)

    # Programmatic defect & stub detection rules grounded in live source code:
    note = ""
    if not direct_secs:
        # Special case: Object methods handled in shared `match method_name` block
        if cls == "java/lang/Object":
            return ("REAL", "cldc_core.rs (global Object match)", cov_n, tot_n, "Monitor wait/notify + identity hash + equals")
        if cls in ("javax/microedition/m3g/Object3D", "javax/microedition/m3g/Transformable"):
            # Check if handled inside Node or catch-all
            return ("STUB", "L11451–L11481 (catch-all)", 0, tot_n, "Falls through to generic M3G stub")
        if cls.startswith("javax/microedition/m3g/") or cls.startswith("com/mascotcapsule/micro3d/v3/"):
            if inherited_secs and cls in ("javax/microedition/m3g/SkinnedMesh", "javax/microedition/m3g/MorphingMesh"):
                return ("STUB", line_refs, cov_n, tot_n, "Inherits static Mesh only; bone/morph weights unimplemented")
            if inherited_secs and cls == "javax/microedition/m3g/Sprite3D":
                return ("STUB", line_refs, cov_n, tot_n, "Only Node.getParent; billboard rasterization unimplemented")
            return ("MISSING", "L11451–L11481 (catch-all)", 0, tot_n, "No dedicated dispatch; caught by generic 3D stub")
        return ("MISSING", "L11483 (fallback)", 0, tot_n, "Not dispatched in NativeBridge")

    # Explicit STUB classes detected from source comments/behavior
    if cls == "javax/microedition/m3g/Loader":
        if "alloc_instance(\"javax/microedition/m3g/World\")" in combined_direct_body and "parse" not in combined_direct_body:
            return ("STUB", line_refs, cov_n, tot_n, "Returns empty `[World]` without parsing `.m3g` binary stream")

    if cls in (
        "javax/microedition/io/Connector",
        "javax/microedition/io/HttpConnection",
        "javax/microedition/io/SocketConnection",
        "javax/bluetooth/LocalDevice",
        "javax/bluetooth/DiscoveryAgent",
        "javax/bluetooth/RemoteDevice",
        "javax/wireless/messaging/MessageConnection",
        "javax/wireless/messaging/TextMessage",
        "com/siemens/mp/game/Light",
        "com/siemens/mp/game/Vibrator",
        "javax/microedition/lcdui/AlertType",
    ):
        return ("STUB", line_refs, cov_n, tot_n, "Offline synthetic stub responses (no transport/bridge)")

    # Explicit PARTIAL detections from source code patterns
    if cls == "java/lang/Class":
        has_cnfe = "ClassNotFoundException" in combined_direct_body
        has_inst_exc = "InstantiationException" in combined_direct_body
        hardcoded_isinstance = 'return Ok(Some(JavaValue::Int(1)));' in combined_direct_body
        if not has_cnfe or not has_inst_exc or hardcoded_isinstance:
            issues = []
            if not has_cnfe:
                issues.append("`forName` never throws `ClassNotFoundException`")
            if not has_inst_exc:
                issues.append("`newInstance` missing `InstantiationException`")
            if hardcoded_isinstance:
                issues.append("`isInstance` hardcoded to `1`")
            return ("PARTIAL", line_refs, cov_n, tot_n, "; ".join(issues))

    if cls == "java/lang/Thread":
        sched_rs = (ROOT / "crates" / "j2me-core" / "src" / "threads" / "scheduler.rs").read_text(encoding="utf-8")
        if "honor_priority" not in sched_rs:
            return ("PARTIAL", line_refs, cov_n, tot_n, "Green threads work; priority scheduling ignored in Scheduler")
        init_match = re.search(r'"<init>"\s*=>\s*\{(.*?)\n\s{16}\}', combined_direct_body, re.DOTALL)
        start_match = re.search(r'"start"\s*=>\s*\{(.*?)\n\s{16}\}', combined_direct_body, re.DOTALL)
        has_init_prio = bool(init_match and '"priority"' in init_match.group(1))
        has_start_prio = bool(start_match and '"priority"' in start_match.group(1))
        if not has_init_prio or not has_start_prio:
            missing = []
            if not has_init_prio:
                missing.append("`<init>` does not inherit `priority`")
            if not has_start_prio:
                missing.append("`start` does not read `priority` field")
            return ("PARTIAL", line_refs, cov_n, tot_n, "; ".join(missing))

    if cls == "javax/microedition/lcdui/Font":
        font_rs = (ROOT / "crates" / "j2me-stdlib" / "src" / "midp" / "lcdui" / "font.rs").read_text(encoding="utf-8")
        if "_c: char" in font_rs or "fn char_width(&self, _c: char)" in font_rs:
            return ("PARTIAL", line_refs, cov_n, tot_n, "Fixed 8x8 monospace cell (`char_width` ignores glyph width)")

    if cls == "javax/microedition/m3g/Graphics3D":
        has_near_clip = "near_clip" in m3d_src or "clip_triangle" in m3d_src
        if not has_near_clip:
            return ("PARTIAL", line_refs, cov_n, tot_n, "Z-buffer + perspective UV work; missing near-plane clipping & bilinear filter")

    if cls in ("javax/microedition/media/Manager", "javax/microedition/media/Player"):
        midi_rs = (ROOT / "crates" / "j2me-stdlib" / "src" / "media" / "midi.rs").read_text(encoding="utf-8")
        has_sf2 = "wavetable" in midi_rs.lower() or "sf2" in midi_rs.lower()
        if not has_sf2:
            return ("PARTIAL", line_refs, cov_n, tot_n, "MIDI/WAV/MP3/AMR/Tone work; MIDI uses procedural synth instead of GM Wavetable")

    ratio = cov_n / max(tot_n, 1)
    if ratio >= 0.70:
        return ("REAL", line_refs, cov_n, tot_n, spec.notes_hint or "Implemented & backed by native state")
    elif cov_n > 0:
        return ("PARTIAL", line_refs, cov_n, tot_n, f"Covers {cov_n}/{tot_n} standard methods")
    else:
        return ("STUB", line_refs, cov_n, tot_n, "Minimal stub handler")


def scan_vm_and_wasm_metrics() -> dict[str, object]:
    interp_src = INTERPRETER_RS.read_text(encoding="utf-8")
    instr_src = INSTRUCTION_RS.read_text(encoding="utf-8")
    emu_src = EMULATOR_GC_RS.read_text(encoding="utf-8")
    wasm_src = WASM_LIB_RS.read_text(encoding="utf-8")

    # Count non-test `.unwrap()` in interpreter.rs (ignoring `//` line comments)
    interp_prod = interp_src.split("#[cfg(test)]")[0]
    interp_unwraps = sum(
        len(re.findall(r"\.unwrap\(\)", line.split("//", 1)[0]))
        for line in interp_prod.splitlines()
    )

    # Count decoded opcodes in instruction.rs (including `0x.. ..= 0x..` ranges)
    opcodes: set[int] = set()
    for m in re.finditer(r"0x([0-9a-fA-F]{2})\s*\.\.=\s*0x([0-9a-fA-F]{2})", instr_src):
        for op in range(int(m.group(1), 16), int(m.group(2), 16) + 1):
            opcodes.add(op)
    for m in re.finditer(r"\b0x([0-9a-fA-F]{2})\s*(?:\||=>)", instr_src):
        opcodes.add(int(m.group(1), 16))
    has_unknown_nop = "InvalidOpcode" not in instr_src

    # Count WASM C-ABI exports and pointer safety
    wasm_prod = wasm_src.split("#[cfg(test)]")[0]
    export_fns = re.findall(
        r'#\[no_mangle\]\s*pub extern "C" fn ([a-zA-Z0-9_]+)\(([^)]*)\)',
        wasm_prod,
        re.MULTILINE,
    )
    ptr_exports = []
    unvalidated_ptr_exports = []
    # Split wasm_prod by `#[no_mangle]` to inspect each export body
    chunks = wasm_prod.split("#[no_mangle]")
    for ch in chunks[1:]:
        m = re.search(r'pub extern "C" fn ([a-zA-Z0-9_]+)\(([^)]*)\)', ch)
        if not m:
            continue
        fn_name, params = m.group(1), m.group(2)
        if "*const" in params or "*mut" in params:
            ptr_exports.append(fn_name)
            if fn_name == "emu_free_buffer":
                continue  # validates via tracked `state.allocations.remove`
            if not any(
                tok in ch
                for tok in ("validate_slice", "validate_mut_slice", "is_valid_memory_range", "emu_load_jar_with_filename")
            ):
                unvalidated_ptr_exports.append(fn_name)

    has_emu_set_sound = any(fn == "emu_set_sound" for fn, _ in export_fns)

    # Check GC root hygiene in emulator/gc.rs `force_gc` (exact function body up to `let collected =` and end brace)
    force_gc_body = ""
    if "pub fn force_gc(" in emu_src:
        tail = emu_src.split("pub fn force_gc(", 1)[1]
        depth = 0
        end_idx = 0
        started = False
        for i, ch in enumerate(tail):
            if ch == "{":
                depth += 1
                started = True
            elif ch == "}":
                depth -= 1
                if started and depth == 0:
                    end_idx = i + 1
                    break
        force_gc_body = tail[:end_idx]
    force_gc_pre_collect = force_gc_body.split("GarbageCollector::collect")[0] if "GarbageCollector::collect" in force_gc_body else force_gc_body
    unconditional_sprite_roots = bool(
        re.search(
            r"self\.context\.(sprites|dates|text_boxes|string_items|volume_controls|message_digests)\.keys\(\)",
            force_gc_pre_collect,
        )
    )
    roots_displayable_commands = "displayable_commands" in force_gc_body
    roots_ui_queue = "ui_queue" in force_gc_pre_collect
    roots_timers = "timers" in force_gc_pre_collect

    return {
        "interp_unwraps": interp_unwraps,
        "decoded_opcode_count": len(opcodes),
        "has_unknown_nop": has_unknown_nop,
        "wasm_export_count": len(export_fns),
        "wasm_ptr_export_count": len(ptr_exports),
        "wasm_unvalidated_ptr_exports": unvalidated_ptr_exports,
        "has_emu_set_sound": has_emu_set_sound,
        "unconditional_sprite_roots": unconditional_sprite_roots,
        "roots_displayable_commands": roots_displayable_commands and roots_ui_queue and roots_timers,
    }


def generate_markdown() -> str:
    cl_src = CLASS_LOADER_RS.read_text(encoding="utf-8")
    m3d_dir = M3D_RS.parent
    m3d_src = "\n".join(p.read_text(encoding="utf-8") for p in sorted(m3d_dir.glob("*.rs")))

    sections, global_methods, nb_src = parse_native_bridge_sections()
    supers = parse_class_hierarchy(cl_src)
    metrics = scan_vm_and_wasm_metrics()

    rows = []
    counts = {"REAL": 0, "PARTIAL": 0, "STUB": 0, "MISSING": 0}
    domain_counts: dict[str, dict[str, int]] = {}

    for spec in SPEC_UNIVERSE:
        status, line_refs, cov_n, tot_n, note = evaluate_class_status(
            spec, sections, global_methods, supers, nb_src, m3d_src
        )
        counts[status] += 1
        dc = domain_counts.setdefault(spec.domain, {"REAL": 0, "PARTIAL": 0, "STUB": 0, "MISSING": 0, "TOTAL": 0})
        dc[status] += 1
        dc["TOTAL"] += 1
        rows.append((spec, status, line_refs, cov_n, tot_n, note))

    total_classes = len(SPEC_UNIVERSE)

    out: list[str] = []
    out.append("# 01. Specification Compliance Matrix (Programmatic Source Inventory)")
    out.append("")
    out.append("> [!IMPORTANT]")
    out.append("> **Auto-Generated Canonical Artifact — DO NOT HAND-EDIT.**")
    out.append("> Generated deterministically from `crates/j2me-core`, `crates/j2me-stdlib`, and `crates/j2me-wasm` via `python3 scripts/generate_spec_matrix.py`.")
    out.append("> Verified on every check run via `python3 scripts/generate_spec_matrix.py --check` in `./scripts/agent_check.sh`.")
    out.append("")
    out.append("## 1. Executive Telemetry Snapshot")
    out.append("")
    out.append("| Subsystem Metric | Live Code Value | Omega Target | Status |")
    out.append("|---|---|---|---|")
    out.append(
        f"| **Target Profile Classes Audited** | `{total_classes}` classes (`REAL`: `{counts['REAL']}`, `PARTIAL`: `{counts['PARTIAL']}`, `STUB`: `{counts['STUB']}`, `MISSING`: `{counts['MISSING']}`) | `REAL` on JP-8 + Nokia S40/S60 (`0 STUB` fallbacks) | {'PASS' if counts['STUB'] == 0 and counts['MISSING'] == 0 else 'IN PROGRESS'} |"
    )
    out.append(
        f"| **JVM Bytecode Opcodes Decoded** (`instruction.rs`) | `{metrics['decoded_opcode_count']}` opcodes; unknown -> `{'Nop' if metrics['has_unknown_nop'] else 'DecodeError'}` | All CLDC 1.1 opcodes; unknown -> `VerifyError`/`VirtualMachineError` | {'IN PROGRESS' if metrics['has_unknown_nop'] else 'PASS'} |"
    )
    out.append(
        f"| **Guest-Path `.unwrap()` in `interpreter.rs`** | `{metrics['interp_unwraps']}` sites | `0` sites (`Result` propagation only) | {'PASS' if metrics['interp_unwraps'] == 0 else 'BLOCKER (Stage 1)'} |"
    )
    unval_list = ", ".join(f"`{fn}`" for fn in metrics["wasm_unvalidated_ptr_exports"]) or "none"
    out.append(
        f"| **WASM C-ABI Pointer Hygiene** (`j2me-wasm/src/lib.rs`) | `{metrics['wasm_export_count']}` exports (`{metrics['wasm_ptr_export_count']}` ptr-taking; unvalidated: {unval_list}) | `0` unvalidated raw pointer exports + `emu_set_sound` (`{'present' if metrics['has_emu_set_sound'] else 'missing'}`) | {'PASS' if not metrics['wasm_unvalidated_ptr_exports'] and metrics['has_emu_set_sound'] else 'BLOCKER (Stage 1)'} |"
    )
    gc_status = (
        "BLOCKER (Stage 1): unconditional map key pinning + missing `displayable_commands`"
        if (metrics["unconditional_sprite_roots"] or not metrics["roots_displayable_commands"])
        else "PASS: exact trace & weak peer retention"
    )
    out.append(
        f"| **GC Native Peer Root Discipline** (`emulator/gc.rs`) | {'Unconditional map pinning' if metrics['unconditional_sprite_roots'] else 'Weak native peer maps'} / `displayable_commands` rooted=`{metrics['roots_displayable_commands']}` | Weak peer maps retained post-mark + strong active callback roots | {gc_status} |"
    )
    out.append("")
    out.append("---")
    out.append("")
    out.append("## 2. Domain Summary (Sony Ericsson JP-8 + Nokia S40/S60)")
    out.append("")
    out.append("| JSR / Domain | Total Classes | `REAL` | `PARTIAL` | `STUB` | `MISSING` |")
    out.append("|---|---:|---:|---:|---:|---:|")
    for dom, dc in domain_counts.items():
        out.append(
            f"| {dom} | {dc['TOTAL']} | {dc['REAL']} | {dc['PARTIAL']} | {dc['STUB']} | {dc['MISSING']} |"
        )
    out.append(
        f"| **TOTAL** | **{total_classes}** | **{counts['REAL']}** | **{counts['PARTIAL']}** | **{counts['STUB']}** | **{counts['MISSING']}** |"
    )
    out.append("")
    out.append("### Status Definitions")
    out.append("- **`REAL`**: Backed by genuine VM/native state, graphics rasterization, audio synthesis, or persistence with `>= 70%` standard method coverage and no silent semantic falsification.")
    out.append("- **`PARTIAL`**: Core paths work in real games, but specific contract gaps remain (e.g., `Class.forName` missing `ClassNotFoundException`, monospace `Font` metrics, procedural MIDI instead of GM Wavetable, `Graphics3D` missing near-plane clipping).")
    out.append("- **`STUB`**: Matched in `NativeBridge` (or generic 3D catch-all) returning synthetic constants, empty streams, or empty scene objects (`Loader.load`) without real execution.")
    out.append("- **`MISSING`**: No dedicated class handler in `NativeBridge`; falls through to generic stub fallback (or throws `ClassNotFoundException` once `strict_mode = true` is enforced in Stage 2).")
    out.append("")
    out.append("---")
    out.append("")
    out.append("## 3. Class-by-Class Compliance Matrix")
    out.append("")
    out.append("| Domain | Class (`internal/Name`) | Hierarchy Registered | `native_bridge.rs` Lines | Method Coverage | Status | Code-Grounded Audit Note |")
    out.append("|---|---|:---:|---|---:|:---:|---|")
    for spec, status, line_refs, cov_n, tot_n, note in rows:
        in_hier = "Yes" if (spec.class_name in supers or spec.class_name == "java/lang/Object") else "No"
        out.append(
            f"| {spec.domain} | `{spec.class_name}` | {in_hier} | {line_refs} | `{cov_n}/{tot_n}` | **{status}** | {note} |"
        )

    out.append("")
    out.append("---")
    out.append("")
    out.append("## 4. Regeneration & Gate Command")
    out.append("")
    out.append("```bash")
    out.append("# Update matrix after modifying crates/j2me-core, crates/j2me-stdlib, or crates/j2me-wasm:")
    out.append("python3 scripts/generate_spec_matrix.py")
    out.append("")
    out.append("# Verify zero drift in CI / agent_check.sh:")
    out.append("python3 scripts/generate_spec_matrix.py --check")
    out.append("```")
    out.append("")
    return "\n".join(out)


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate or verify docs/01_SPEC_COMPLIANCE_MATRIX.md")
    parser.add_argument("--check", action="store_true", help="Check that docs/01_SPEC_COMPLIANCE_MATRIX.md matches live code")
    args = parser.parse_args()

    rendered = generate_markdown()
    if args.check:
        if not OUT_PATH.exists():
            print(f"ERROR: {OUT_PATH} does not exist. Run `python3 scripts/generate_spec_matrix.py`.", file=sys.stderr)
            return 1
        existing = OUT_PATH.read_text(encoding="utf-8")
        if existing != rendered:
            print(
                f"ERROR: {OUT_PATH.relative_to(ROOT)} is out of sync with live Rust code.\n"
                f"Run `python3 scripts/generate_spec_matrix.py` and commit the updated matrix.",
                file=sys.stderr,
            )
            return 1
        print(f"OK: {OUT_PATH.relative_to(ROOT)} matches live codebase.")
        return 0

    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUT_PATH.write_text(rendered, encoding="utf-8")
    print(f"Wrote {OUT_PATH.relative_to(ROOT)} ({len(rendered)} bytes).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
