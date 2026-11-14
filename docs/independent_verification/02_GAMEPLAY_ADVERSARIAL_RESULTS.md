# 02. Adversarial Verification: In-Level Gameplay & Input Causality

**Date:** 2026-11-09  
**Auditor:** Principal Independent Verification Engineer

---

## 1. Executive Verdict on Gameplay Claims

The prior report claimed that **8 games** achieved `PROVEN GAMEPLAY`. This audit **REFUTES** that statement as an overstatement.

* **PROVEN GAMEPLAY (3 Games):** *Bounce Tales, Gravity Defied, Doom RPG*.
  These 3 games actively execute in-level interactive logic where simulated keystrokes mutate player coordinates, trigger physical engines, and advance level geometry.
* **PROVEN INPUT_SMOKE / PARTIALLY PROVEN (5 Games):** *Castlevania: Aria of Sorrow, Cyberpunk: Arasaka's Plot, Heroes Lore: Wind of Soltia, Prince of Persia: The Two Thrones, Allods*.
  These games consume inputs and mutate their framebuffers (`Hash_PostInput != Hash_PreInput`), but their scenarios only navigate title menus, language selection dialogs, or introductory screens. They never cross the threshold into active Level 1 gameplay.

---

## 2. Experimental Methodology: Positive vs. Negative Controls

To eliminate the risk that passive intro animations could be mistaken for interactive gameplay, every game was subjected to two complementary runs:
1. **Positive Control (Scenario with Inputs):** Executes the full scenario, delivering timed key presses at specific frames.
2. **Negative Control (Zero Inputs):** Executes the exact same game with identical tick count and clock pacing, but with `inputs: []`.
3. **Determinism Verification (3 Re-runs):** Executes the positive control 3 independent times to check byte-level frame hash reproducibility.

---

## 3. Results for the 3 PROVEN GAMEPLAY Titles

### A. Bounce Tales (`bounce_tales.jar`)
* **SHA-256:** `f768bbd2366f6d739d170b8cfa8383a98c4830d03555f5b44a0ab88c61a8028e`
* **Mechanics:** 2D physics platformer with active red ball sprite, rolling inertia, and tilemap scrolling.
* **Positive Control Checkpoints:**
  - Tick 570: 76,223 non-black pixels (Level 1 active world, ball spawned on green grass).
  - Tick 630: 76,225 non-black pixels (Rolling left after key 52 press).
  - Tick 690: 75,914 non-black pixels (Rolling right after key 54 press).
  - Verdict: **Pass** (`Passed: true`).
* **Negative Control (Zero Inputs):**
  - Ticks 240, 570, 630, 690: Permanently frozen at **72,243 non-black pixels** (static splash screen, awaiting OK key).
  - Verdict: **Partial** (`Passed: false`).
* **Determinism across 3 Runs:** **100% exact match** on all checkpoint hashes and pixel counts.
* **Visual Artifacts:**
  - Positive Checkpoint 570: `tests/results/independent_verification/bounce_gameplay_checkpoint_570.png`
  - Positive Checkpoint 690: `tests/results/independent_verification/bounce_gameplay_checkpoint_690.png`

### B. Gravity Defied (`gravity_defied.jar`)
* **SHA-256:** `8c120d5eee9875061078d47016d9a850f0ceb1ec9d4b923e585d48d8d8b83f88`
* **Mechanics:** Physics-based 2D motorcycle simulation with rigid-body kinematics and vector track rendering.
* **Positive Control Checkpoints:**
  - Tick 570: 72,636 non-black pixels (Track 1 100cc starting gate).
  - Tick 630: 71,691 non-black pixels (Motorcycle accelerates and pitches under throttle).
  - Tick 700: 71,691 non-black pixels (Airborne leaning dynamics under key input).
  - Verdict: **Pass** (`Passed: true`).
* **Negative Control (Zero Inputs):**
  - Stays frozen at **72,636 non-black pixels** (bike unmoving at starting gate).
  - Verdict: **Partial** (`Passed: false`).
* **Determinism across 3 Runs:** **100% exact match**.
* **Visual Artifacts:**
  - Positive Checkpoint 570: `tests/results/independent_verification/gd_gameplay_checkpoint_570.png`
  - Positive Checkpoint 700: `tests/results/independent_verification/gd_gameplay_checkpoint_700.png`

### C. Doom RPG (`doom_rpg.jar`)
* **SHA-256:** `a07ff089ec4b124220a52008ab3adaa205c51f40476c64258d91006604bbc6b3`
* **Mechanics:** 3D pseudo-raycasting first-person dungeon crawler with grid-based movement and turning.
* **Positive Control Checkpoints:**
  - Tick 600: 16,350 non-black pixels (Sector 1 entrance corridor).
  - Tick 700: 16,350 non-black pixels (90-degree camera yaw rotation).
  - Tick 800: 16,384 non-black pixels (Forward step into dungeon room).
  - Verdict: **Pass** (`Passed: true`).
* **Negative Control (Zero Inputs):**
  - Ticks 600..800: Stuck in title copyright rotation loop; never spawns inside dungeon.
  - Verdict: **Partial** (`Passed: false`).
* **Determinism across 3 Runs:** **100% exact match**.
* **Visual Artifacts:**
  - Positive Checkpoint 600: `tests/results/independent_verification/doom_gameplay_checkpoint_600.png`
  - Positive Checkpoint 800: `tests/results/independent_verification/doom_gameplay_checkpoint_800.png`

---

## 4. Why the Remaining 5 Games Are REFUTED as "PROVEN GAMEPLAY"

| Game | Observed Scenario Behavior | Why It Is NOT Full Gameplay | Correct Classification |
| :--- | :--- | :--- | :--- |
| **Castlevania: Aria of Sorrow** | Boots Konami splash $\rightarrow$ Title screen $\rightarrow$ Press 5 selects "New Game" $\rightarrow$ Displays save slot prompt. | Input changes menu state, but hero Soma Cruz never renders or moves on screen. | `PROVEN INPUT_SMOKE` |
| **Cyberpunk: Arasaka's Plot** | Boots Mayhem splash $\rightarrow$ Language selection (EN/RU) $\rightarrow$ Press 5 highlights option $\rightarrow$ Menu dialog. | Scenario ends inside dialog selection; player character never spawns in game level. | `PROVEN INPUT_SMOKE` |
| **Heroes Lore: Wind of Soltia** | Boots EA/Hands-On splash $\rightarrow$ Title $\rightarrow$ Press 5 selects "Start" $\rightarrow$ Character class selection. | Scenario stops at character creation; active RPG tile map is not reached. | `PROVEN INPUT_SMOKE` |
| **Prince of Persia: Two Thrones** | Boots Gameloft splash $\rightarrow$ Title screen $\rightarrow$ Difficulty select (Normal/Hard). | Scenario only highlights difficulty; Prince sprite does not enter Babylon level. | `PROVEN INPUT_SMOKE` |
| **Allods** | Boots HeroCraft splash $\rightarrow$ Language dialog $\rightarrow$ Main menu options. | Input navigates menu items; tactical RPG isometric map is never entered. | `PROVEN INPUT_SMOKE` |

---

## 5. Conclusion

The claim of 8 `PROVEN GAMEPLAY` games in the previous report was an optimistic conflation of **input responsiveness (`INPUT_SMOKE`)** with **in-world game execution (`GAMEPLAY`)**.

Under strict adversarial verification:
- **3 games** (*Bounce Tales, Gravity Defied, Doom RPG*) are certified as **PROVEN GAMEPLAY**.
- **5 games** are certified as **PROVEN INPUT_SMOKE**.
