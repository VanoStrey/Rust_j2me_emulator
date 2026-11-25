> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 09. Remaining Defects, Technical Debt & Limitations
## Transparent Inventory of Unimplemented APIs, Architectural Debt & Edge Cases

---

## 1. Unimplemented or Partially Implemented APIs

While the 8 canonical commercial games execute with full stability, full MIDP 2.0 / JSR coverage remains ongoing:

1. **JSR 184 (Mobile 3D Graphics - M3G)**:
   - Status: `PARTIALLY IMPLEMENTED` (Software rasterizer stub exists in `crates/j2me-stdlib/src/m3g/`).
   - Impact: Games requiring full hardware M3G (e.g. *V-Rally 3D*, *Asphalt 3D*) fall back to software polygon rendering or unsupported feature warnings.
2. **JSR 75 (FileConnection and PIM)**:
   - Status: `STUBBED`.
   - Impact: Games attempting to access local device photos, contacts, or external microSD cards receive `SecurityException` or empty directories.
3. **JSR 120 / 205 (Wireless Messaging API - WMA / SMS)**:
   - Status: `STUBBED`.
   - Impact: Games attempting to send premium SMS for unlock codes receive synthetic successful delivery responses without network activity.
4. **JSR 82 (Bluetooth / OBEX)**:
   - Status: `UNIMPLEMENTED`.
   - Impact: Local peer-to-peer multiplayer via Bluetooth is not supported.

---

## 2. Audio Subsystem Edge Cases

1. **Polyphonic MIDI Bank Limitations**:
   - Soundfont rendering relies on a lightweight General MIDI SoundFont (`libmidi`).
   - Complex Yamaha SMAF (`.mmf`) synthetic ringtones used by certain Japanese carrier games require proprietary ADPCM decoding which is not yet fully parity-matched.
2. **AudioWorklet Detached Contexts**:
   - In rare mobile browser scenarios (iOS Safari low memory termination), the `AudioContext` may enter `suspended` state if the user navigates away and returns. The frontend re-initiates the context on the next touch event, but audio frames during the suspension window are discarded.

---

## 3. LCDUI Text Rendering & Font Metrics

1. **Font Width Variations**:
   - Different handset manufacturers (Nokia, Sony Ericsson, Motorola, Samsung) implemented slightly differing font metrics (`Font.stringWidth()`).
   - The emulator uses standardized Nokia 6300 font metrics. In titles that compute menu spacing down to the exact pixel (e.g. certain Gameloft localized dialogs), text can occasionally exhibit minor 1-2 pixel clipping at line ends.

---

## 4. Multi-Threading & Green Thread Preemption

1. **Cooperative Yield Points**:
   - Green threads yield cooperatively at backward branch opcodes (`goto`, `if_*`, `tableswitch`) and blocking I/O calls.
   - Extremely tight computation loops (e.g. heavy crypto without loop branches) could theoretically delay thread scheduling for several milliseconds. In all tested commercial games, standard loop boundaries are present and preempt smoothly.

---

## 5. In-Level Gameplay Automation Depth

1. **Automated Scenario Depth vs Interactive Capabilities**:
   - **Full In-Level Automation Proven (3 games)**: *Bounce Tales*, *Gravity Defied*, and *Doom RPG* have end-to-end automated scripts navigating menus, loading level 1, and executing platforming/combat/physics loops with verified distinct checkpoint hashes.
   - **Menu/Smoke Automation Proven (5 games)**: *Castlevania*, *Cyberpunk*, *Heroes Lore*, *Prince of Persia*, and *Allods* reliably navigate warning prompts, language screens, audio confirmation, and character creation. However, their automated CLI test scripts do not yet drive deep into active level 1 gameplay. Their in-level gameplay status is categorized honestly as `PARTIALLY PROVEN`.

---

## 6. Headless Safari Automation Constraints

1. **macOS Safari Sandbox Restriction**:
   - macOS requires manual GUI intervention in Safari Developer Settings ("Allow Remote Automation") before `safaridriver` can establish a W3C WebDriver session.
   - Automated Headless Chrome via CDP serves as the primary automated browser regression harness, while Safari requires manual interactive verification or pre-authorized developer profiles.
