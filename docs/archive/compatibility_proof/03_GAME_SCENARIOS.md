> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 03. Commercial Game Scenario Specifications
## Full Specification of the 24 Automated Test Scenarios Across 8 Canonical Titles

---

## 1. The Canonical Commercial Sample

The test suite evaluates 8 diverse commercial J2ME games representing different developers, engines, graphic techniques, audio APIs, and hardware platforms:

1. **Bounce Tales** (Nokia / Rovio, 2008): FullCanvas physics platformer, complex sprite masking, custom Nokia UI DirectGraphics.
2. **Castlevania: Order of Shadows** (Konami, 2007): Advanced tilemap scrolling, multi-layer parallax, dynamic audio playback, RMS save states.
3. **Cyberpunk: Arasaka's Plot** (Mayhem Studio, 2007): Isometric 2.5D rendering, directional sprite flipping, multi-channel sound effects.
4. **Doom RPG** (id Software / Fountainhead Entertainment, 2005): 3D turn-based raycasting engine, complex constant pool manipulation, turn-based input state machine.
5. **Gravity Defied: Code Red** (Codebrew Software, 2004): Vector graphics physics engine, intensive floating-point emulation, millisecond key responsiveness.
6. **Heroes Lore: Wind of Soltia** (EA Mobile / Hands-On, 2008): Massive RPG, complex RMS character serialization, multi-frame story dialogs.
7. **Prince of Persia: The Two Thrones** (Gameloft, 2005): Fluid skeletal animation, Gameloft proprietary audio engine, high-density sprite transformations.
8. **Allods (Allods Mobile)** (HeroCraft, 2006): Complex isometric RPG, party creation, high-density LCDUI event queue.

---

## 2. The 3 Scenario Archetypes

Each game is evaluated across three distinct scenario contracts:

### Archetype A: `INIT` (Boot, Manifest & Title Screen)
- **Goal**: Verify clean class loading, MIDlet lifecycle progression from `INIT` to `RUNNING`, initialization of display structures, and rendering of the primary title or splash screen.
- **Contract**: Zero exceptions, valid non-black framebuffer pixels, thread scheduler active.

### Archetype B: `GAMEPLAY` (Input Dispatch, State Transition & Interaction)
- **Goal**: Deliver precise keypad sequences (navigation, softkeys, action buttons) to advance past splash screens, select menu options, or control in-game characters.
- **Contract**: Keypad events dequeued, `InpAff: True` (gameplay progress detected), framebuffer hash transitions to a distinct visual state, zero crashes.

### Archetype C: `LONGRUNNING` (Sustained Execution, GC Stability & Memory Boundedness)
- **Goal**: Execute 1,000+ continuous frame ticks under active simulation to audit garbage collection, object allocation stability, and deadlock freedom.
- **Contract**: Heap live object count bounded, zero memory leaks, continuous framebuffer refresh, zero deadlocks.

---

## 3. Detailed Scenario Matrix

| Scenario File | Game | Archetype | Target Resolution | Key Sequence Dispatched | Expected Checkpoint Criteria |
|:--------------|:-----|:----------|:------------------|:------------------------|:-----------------------------|
| `allods_init.json` | Allods | `INIT` | 240x320 | None | Non-black splash screen, 0 uncaught exceptions |
| `allods_gameplay.json` | Allods | `GAMEPLAY` | 240x320 | Key 53 (FIRE), Key -6 (SOFT1) | Title screen -> Menu state transition, InpAff=True |
| `allods_longrunning.json` | Allods | `LONGRUNNING` | 240x320 | Continuous ticks | 1,000 ticks, bounded heap, 0 deadlocks |
| `bounce_tales_init.json` | Bounce Tales | `INIT` | 240x320 | None | Red ball splash screen, 76,800 non-black px |
| `bounce_tales_gameplay.json` | Bounce Tales | `GAMEPLAY` | 240x320 | Key 53 (FIRE), Key -6 (SOFT1) | Splash -> Level select progression, InpAff=True |
| `bounce_tales_longrunning.json` | Bounce Tales | `LONGRUNNING` | 240x320 | Continuous ticks | 1,000 ticks, stable GC cycles, 0 leaks |
| `castlevania_init.json` | Castlevania | `INIT` | 240x320 | None | Konami logo & intro screen, 0 exceptions |
| `castlevania_gameplay.json` | Castlevania | `GAMEPLAY` | 240x320 | Key -6 (SOFT1), Key 53 (FIRE) | Title -> Main menu progression, InpAff=True |
| `castlevania_longrunning.json` | Castlevania | `LONGRUNNING` | 240x320 | Continuous ticks | 1,000 ticks, tilemap active, 0 deadlocks |
| `cyberpunk_init.json` | Cyberpunk | `INIT` | 176x208 | None | Mayhem Studio splash screen |
| `cyberpunk_gameplay.json` | Cyberpunk | `GAMEPLAY` | 176x208 | Key -5 (FIRE), Key -4 (RIGHT) | Sprite flip & movement test, InpAff=True |
| `cyberpunk_longrunning.json` | Cyberpunk | `LONGRUNNING` | 176x208 | Continuous ticks | 1,000 ticks, bounded sprite memory |
| `doom_rpg_init.json` | Doom RPG | `INIT` | 240x320 | None | id Software splash screen |
| `doom_rpg_gameplay.json` | Doom RPG | `GAMEPLAY` | 240x320 | Key -5 (FIRE), Key 53 (ACTION) | Splash -> Title menu progression, InpAff=True |
| `doom_rpg_longrunning.json` | Doom RPG | `LONGRUNNING` | 240x320 | Continuous ticks | 1,000 ticks, 3D raycasting stability |
| `gravity_defied_init.json` | Gravity Defied | `INIT` | 176x220 | None | Codebrew splash & title screen |
| `gravity_defied_gameplay.json` | Gravity Defied | `GAMEPLAY` | 176x220 | Key 53 (FIRE), Key -1 (UP) | Menu -> Track select progression, InpAff=True |
| `gravity_defied_longrunning.json` | Gravity Defied | `LONGRUNNING` | 176x220 | Continuous ticks | 1,000 ticks, physics stability, 0 NaN |
| `heroes_lore_init.json` | Heroes Lore | `INIT` | 240x320 | None | EA Mobile splash screen |
| `heroes_lore_gameplay.json` | Heroes Lore | `GAMEPLAY` | 240x320 | Key -6 (SOFT1), Key 53 (FIRE) | Title -> New Game character select, InpAff=True |
| `heroes_lore_longrunning.json` | Heroes Lore | `LONGRUNNING` | 240x320 | Continuous ticks | 1,000 ticks, RMS save stability, 0 leaks |
| `prince_of_persia_init.json` | Prince of Persia | `INIT` | 176x208 | None | Gameloft splash screen |
| `prince_of_persia_gameplay.json` | Prince of Persia | `GAMEPLAY` | 176x208 | Key -5 (FIRE), Key 53 (ACTION) | Title -> Language & menu, InpAff=True |
| `prince_of_persia_longrunning.json` | Prince of Persia | `LONGRUNNING` | 176x208 | Continuous ticks | 1,000 ticks, skeletal animation stability |
