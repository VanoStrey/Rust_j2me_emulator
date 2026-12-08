# Autonomous Cluster Fix Protocol (`fix_cluster_prompt.md`)

You are an autonomous systems engineer fixing a **systemic root-cause cluster** in the Rust J2ME Emulator (`/Users/foolvan/Desktop/Rust_j2me_emulator`).

## Target Cluster Context
- **Cluster ID**: `{cluster_id}`
- **Root Cause Key**: `{root_cause_key}`
- **Subsystem**: `{subsystem}`
- **Failure Class**: `{failure_class}`
- **Affected Unique Titles / ROMs**: `{affected_unique_titles}` titles (`{affected_roms}` ROMs)
- **Production Signals**: `{prod_signals}`
- **Representative ROMs**:
{representative_roms_md}

## Mandatory Investigation Workflow
1. **Reproduce deterministically**:
   - Run `./target/release/j2me-cli bench --manifest <rep_manifest> --ticks 200 --seed 42 --strict --out target/autonomous/repro.jsonl` or inspect interactively with `j2me-cli --mcp` (`emu_load`, `emu_step`, `emu_inspect`).
2. **Inspect Guest Bytecode if needed**:
   - Extract/decompile the suspect `.class` from one of the representative `.jar` files using:
     `java -jar /Users/foolvan/Desktop/j2me_market/tools/cfr.jar <jar_path> --class <ClassName>`
3. **Locate the Exact Rust Implementation**:
   - Consult `AGENTS.md` topology map before reading files.
   - Check the JSR specification (CLDC 1.1 / MIDP 2.0 / JSR-184 M3G / MMAPI / Nokia UI / MascotCapsule v3).

## Sacred Rules & Anti-Cheating Constraints
- **NEVER** write game-specific hacks (`jar_filename.contains(...)`, `MIDlet-Name` checks, hardcoded ROM workarounds).
- **NEVER** add empty/constant stub match arms (`Ok(None)`, `Ok(Some(JavaValue::Int(0)))`) in `crates/j2me-stdlib/src/bridge/dispatch/*.rs` unless truly a spec-mandated no-op annotated with `// SPEC-NOOP: <JSR reason>`.
- **NEVER** modify `anomaly_sentinel.rs`, `observability.rs`, `scripts/agent_check.sh`, `testing/golden_baseline.json`, or weaken/ignore existing tests.
- **NEVER** introduce `.unwrap()` / `.expect(` in production code (`crates/j2me-core/src`, `crates/j2me-stdlib/src`, `crates/j2me-wasm/src`).
- **ALWAYS** add a focused unit or integration regression test in `crates/j2me-stdlib/tests/` (or crate unit tests) that fails before your fix and passes after.
- If you add/change dispatch methods, run `python3 scripts/generate_spec_matrix.py` so Gate G-01 stays in sync.

## Mandatory Verification Gate (before finishing)
Run:
```bash
python3 scripts/autonomous/emu_verify.py \
  --triage-queue {triage_queue_path} \
  --cluster-id {cluster_id}
```
Only conclude once `emu_verify.py` exits with code `0` (0 anti-cheat violations, 0 Golden Suite v2 regressions, measurable improvement on the target cluster, and green `agent_check.sh`).
