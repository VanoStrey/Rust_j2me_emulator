# Latest Reproducible Corpus & Golden 100 Verification

- **Date**: 2026-12-08
- **Base Commit**: `30a1572` (`main`)

## 1. Gate G-07: Golden 100 Manifest & Live Replay

Command:
```bash
cargo build -p j2me-cli --release && ./scripts/verify_golden_100.sh --run 10
```

Observed results:
- Manifest validation: `OK [G-07]: Manifest valid (100 Golden ROMs, 90 zero-exception, 30 audio-active).`
- Live 120-tick replay (`target/release/j2me-cli`): **10/10 passed**:
  1. `BecherCave-cz-se` — PASS
  2. `BrickBubbleRev` — PASS
  3. `HeroesLore-320x240` — PASS
  4. `LOC` — PASS
  5. `FlynnsAdventures-DE-176` — PASS
  6. `CaliforniaCircus` — PASS
  7. `3DCrystal` — PASS
  8. `StarWarsBattleForTheRepublic-240` — PASS
  9. `CreepIs` — PASS
  10. `LegendOfChiyanHeroicSoul-240` — PASS

## 2. Full 7,292-ROM Corpus Triage Snapshot

From the latest full-corpus sweep (`j2me-cli bench` + `scripts/autonomous/emu_triage.py`, 7,292 ROMs):
- `FULL_GAMEPLAY_PASS`: **5,358**
- `MENU_REACHED_PASS`: **1,553**
- `Pass` (failure class): **6,789**
- `FatalGuestException`: 127
- `SilentAudio`: 119
- `SilentExceptionLoop`: 78
- `BlackScreen`: 68
- `WallTimeout`: 59
- `SplashLoopSuspicious`: 27
- `DeadlockOrInfiniteLoop`: 22
- `MissingCriticalApi`: 3

## 3. Reproducibility

```bash
# Fast architectural, clippy, wasm32 & unit/integration gate
./scripts/agent_check.sh

# Full workspace regression suite
./scripts/agent_check.sh --full

# Golden 100 manifest + live replay (pass N = 1..100)
cargo build -p j2me-cli --release && ./scripts/verify_golden_100.sh --run 10
```
