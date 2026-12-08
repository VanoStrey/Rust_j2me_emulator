# Latest Reproducible Corpus & Golden 100 Verification

- **Date**: 2026-12-08
- **Commit**: Current `main` (post stricter `FullGameplayPass` & portable `G-07` hardening)

## 1. Stricter `FullGameplayPass` Criteria (`anomaly_sentinel.rs`)

`SentinelVerdict::FullGameplayPass` now requires:
- `ticks_executed >= 150`
- `unique_scene_hashes.len() >= 4`
- `causal_input_reactions >= 3`
- `framebuffer_changes_count >= 5`
- `max_non_black_pixels >= 500`

Menu-only navigation with fewer reactions/framebuffer changes is classified as `MenuReachedPass`.

## 2. Gate G-07: Portable Manifest & Deterministic Live Replay

`testing/golden_100_manifest.json` now uses portable relative paths (`Games/<rom>.jar`, resolved via `J2ME_ROMS_DIR` or `../j2me_market/roms`).

Command:
```bash
cargo build -p j2me-cli --release && ./scripts/verify_golden_100.sh --run 9
```

Observed deterministic replay results (`--ticks 250 --seed 42`):
- Manifest validation: `OK [G-07]: Manifest valid (100 Golden ROMs, 90 zero-exception, 30 audio-active, portable relative paths).`
- Live replay (`j2me-cli explore`, requiring `FullGameplayPass`, `scenes >= 3`, `reactions >= 3`, `anomalies == 0`): **9/9 passed**:
  1. `BecherCave-cz-se` — `FullGameplayPass` (`scenes=18, reactions=3, anomalies=0`)
  2. `BrickBubbleRev` — `FullGameplayPass` (`scenes=17, reactions=8, anomalies=0`)
  3. `HeroesLore-320x240` — `FullGameplayPass` (`scenes=12, reactions=7, anomalies=0`)
  4. `LOC` — `FullGameplayPass` (`scenes=14, reactions=8, anomalies=0`)
  5. `FlynnsAdventures-DE-176` — `FullGameplayPass` (`scenes=6, reactions=8, anomalies=0`)
  6. `CaliforniaCircus` — `FullGameplayPass` (`scenes=16, reactions=8, anomalies=0`)
  7. `3DCrystal` — `FullGameplayPass` (`scenes=7, reactions=8, anomalies=0`)
  8. `StarWarsBattleForTheRepublic-240` — `FullGameplayPass` (`scenes=7, reactions=8, anomalies=0`)
  9. `CreepIs` — `FullGameplayPass` (`scenes=14, reactions=8, anomalies=0`)

*(Note: rank #10 `LegendOfChiyanHeroicSoul-240` was downgraded to `MenuReachedPass` (`scenes=2, reactions=0`) under the stricter deterministic `--seed 42` check and is no longer counted as a false-positive `FullGameplayPass`.)*

## 3. Reproducibility

```bash
# Fast architectural, clippy, wasm32 & unit/integration gate
./scripts/agent_check.sh

# Full workspace regression suite
./scripts/agent_check.sh --full

# Golden 100 manifest + deterministic live replay
cargo build -p j2me-cli --release && ./scripts/verify_golden_100.sh --run 9
```
