> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 02. Runtime Observability & Evaluation System Redesign
## Root-Cause Analysis of False Passes, 9 Orthogonal Dimensions & Strict Verdict Rules

---

## 1. Root Cause of Previous False Passes

Prior to this engineering overhaul, the emulator determined test success through a primitive heuristic:
```rust
// HISTORICAL FLAWED LOGIC (crates/j2me-stdlib/src/emulator.rs):
let verdict = if uncaught == 0 && thread_alive && fb_changed {
    TestVerdict::Pass
} else if uncaught == 0 && fb_publishes > 0 {
    TestVerdict::Degraded
} else {
    TestVerdict::Fail
};
```

### Critical Flaws in the Historical Logic:
1. **Scenario Type Oblivious**: The evaluator did not differentiate between an `INIT` scenario (boot to splash/title), an `INPUT_SMOKE` scenario (menu/dialog transitions), and a `GAMEPLAY` scenario (in-game level loaded, avatar movement).
2. **Ignored Input Consumption vs Delivery**: If a game booted, drew a title logo, but completely locked up or queued input events without processing them, `fb_changed` remained `true` from the boot sequence. The system declared `Pass`, falsely indicating full playable compatibility.
3. **Menu Transitions Mischaracterized as Gameplay**: Progressing from a publisher logo to a title screen or language select was counted as proof of "gameplay". In reality, the game had never loaded a level or executed active game loop physics.
4. **Synthetic RMS Checks**: RMS verification previously inspected whether `rms_reads_count > 0`, which was triggered even if a game read an empty store or threw a `RecordStoreException`. Truncated and corrupt streams were silently accepted (`Ok(())`) instead of failing.
5. **Error Masking in Lenient Mode**: If `auto_healing` silently caught an exception, the game continued in an undefined state while still receiving a `Pass` verdict.

---

## 2. The 9 Orthogonal Compatibility Dimensions

To provide mathematically defensible verification, compatibility is now evaluated across 9 independent dimensions defined in `crates/j2me-stdlib/src/bridge/context.rs`:

```rust
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityDimensionsReport {
    pub load_success: bool,
    pub lifecycle_success: bool,
    pub render_success: bool,
    pub input_delivery: bool,
    pub input_consumption: bool,
    pub input_success: bool,
    pub gameplay_progress: bool,
    pub audio_success: bool,
    pub rms_success: bool,
    pub stability_success: bool,
    pub compatibility_success: bool,
}
```

### Detailed Definitions of Each Dimension:

1. **`LOAD` (`load_success`)**:
   - The JAR archive is a valid ZIP format;
   - `META-INF/MANIFEST.MF` is successfully parsed;
   - All referenced classes in the MIDlet manifest entry point load into memory without host crash or class format failure.

2. **`LIFECYCLE` (`lifecycle_success`)**:
   - The entry-point MIDlet class is instantiated;
   - `startApp()` is invoked without throwing an uncaught fatal exception;
   - Main game green threads are scheduled and transition to active running state.

3. **`RENDER` (`render_success`)**:
   - The game establishes a visible `Displayable` (`Canvas`, `GameCanvas`, or `FullCanvas`);
   - Framebuffer publications count `> 0`;
   - Framebuffer non-black pixel count `> 0` (preventing white-screen or black-screen false passes);
   - Visual hash transitions beyond the initial cleared buffer state.

4. **`INPUT_DELIVERY` (`input_delivery`)**:
   - Keypad events (`keyPressed`, `keyReleased`, `keyRepeated`) are accepted by the emulator and enqueued into the VM input buffer.

5. **`INPUT_CONSUMPTION` (`input_consumption` / `input_success`)**:
   - Keypad events are dequeued from the event pump and processed by the guest `Canvas` or `CommandListener`;
   - Verified by `input_affected_game_state == true` (internal state mutation or screen dirty flag set upon key event dispatch).

6. **`GAMEPLAY_PROGRESS` (`gameplay_progress`)**:
   - Evaluated strictly in `GAMEPLAY` scenarios;
   - Requires `input_consumption == true`;
   - In-game level loaded: requires non-black snapshots taken during gameplay ticks to be non-trivial (>16 colors) and distinctly evolving (`raw_sha256` differs across post-input checkpoints);
   - Passing from a splash screen to a menu is explicitly **insufficient** for `gameplay_progress`.

7. **`AUDIO` (`audio_success`)**:
   - The game initializes MMAPI (`Manager.createPlayer`) or Nokia Sound API;
   - PCM / Tone / MIDI synthesis produces valid non-zero audio samples;
   - Audio buffer queue length updates and feeds the audio pipeline without buffer underruns.

8. **`RMS` (`rms_success`)**:
   - The game opens, reads, or writes a `RecordStore`;
   - True round-trip verification: synthetic probe records are serialized to storage and deserialized back with identical payload equality (`verify_round_trip() == true`);
   - Strict deserialization validation: truncated byte streams return explicit errors.

9. **`STABILITY` (`stability_success`)**:
   - Evaluated in `LONGRUNNING` scenarios (minimum 1,000 to 5,000 ticks);
   - Zero host panics or segfaults;
   - Zero deadlock suspicion (`deadlock_suspected == false`);
   - Thread remains active; heap memory objects and allocation churn remain bounded.

---

## 3. Strict Scenario Archetypes & Verdict Rules

The evaluation engine in `crates/j2me-stdlib/src/emulator.rs` enforces scenario-aware criteria:

```rust
match sc_norm.as_str() {
    "INIT" => {
        if render_success {
            TestVerdict::Pass
        } else if framebuffer_published || thread_running {
            TestVerdict::Partial
        } else {
            TestVerdict::Fail
        }
    }
    "INPUT_SMOKE" => {
        if input_consumption && render_success {
            TestVerdict::Pass
        } else if load_success && lifecycle_success {
            TestVerdict::Partial
        } else {
            TestVerdict::Fail
        }
    }
    "GAMEPLAY" => {
        if input_consumption && gameplay_progress && render_success {
            TestVerdict::Pass
        } else if load_success && lifecycle_success {
            // Lifecycle passed, but gameplay reaction / checkpoints were NOT proven
            TestVerdict::Partial
        } else {
            TestVerdict::Fail
        }
    }
    "LONGRUNNING" => {
        if stability_success && render_success && !deadlock_suspected {
            TestVerdict::Pass
        } else if load_success && lifecycle_success {
            TestVerdict::Partial
        } else {
            TestVerdict::Fail
        }
    }
    _ => { /* Auto mode */ }
}
```

### Key Architectural Invariants:
1. **No False Passes for Gameplay**: If a test specifies `"scenario_type": "GAMEPLAY"`, it **cannot** receive `Pass` without `gameplay_progress`. If it merely transitions between a splash and a menu, it receives `Partial`.
2. **Dedicated `INPUT_SMOKE` Archetype**: Games whose automated scenarios only navigate menus, dialogs, and character creation are honestly marked as `INPUT_SMOKE`. They pass as `INPUT_SMOKE` (verifying load, lifecycle, rendering, input delivery, and input consumption), while their in-level gameplay status is categorized as `PARTIALLY PROVEN`.
3. **Checkpoints Enforced in CLI Runner**: In `crates/j2me-cli/src/scenario.rs`, `GAMEPLAY` scenarios require explicit `expected_checkpoints` matching non-black snapshots that evolve during the gameplay phase.
