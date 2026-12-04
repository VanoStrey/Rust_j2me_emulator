# Rust J2ME Emulator (CLDC 1.1 / MIDP 2.0 / Nokia UI / JSR-135 / JSR-184 M3G)

Автономный модульный эмулятор платформы **Java 2 Micro Edition**, написанный на **Rust** (~50k SLOC across 4 workspace crates). Компилируется как в нативный бинарник (`j2me-cli` для headless-прогонов, сценарного оракула, фаззинга и пакетного аудита), так и в клиентский **WebAssembly (`wasm32-unknown-unknown`)** с Zero-Copy `RGBA8888` фреймбуфером.

---

## Каноническая документация (Omega Doc-First Architecture)

Вся разработка ведётся по принципу **Doc-First** (`Spec -> Failing Test -> Implementation -> Empirical Verification -> Doc Sync`):

- [`AGENTS.md`](AGENTS.md) — быстрая топология файлов, архитектурные инварианты и словарь контрактов WASM C-ABI.
- [`docs/00_OMEGA_VISION_AND_SCOPE.md`](docs/00_OMEGA_VISION_AND_SCOPE.md) — формальные критерии финала (`OMEGA-1..OMEGA-5`), профили телефонов и политика отказа от заглушек.
- [`docs/01_SPEC_COMPLIANCE_MATRIX.md`](docs/01_SPEC_COMPLIANCE_MATRIX.md) — автогенерируемая по реальному коду матрица покрытия 129 классов J2ME (`scripts/generate_spec_matrix.py`).
- [`docs/02_VM_MEMORY_AND_HOTPATH_SPEC.md`](docs/02_VM_MEMORY_AND_HOTPATH_SPEC.md) — спецификация безотказного интерпретатора, точного GC, `<clinit>`, мониторов, `SymbolId`/`FieldSlot` и формата `J2SS`.
- [`docs/03_VERIFICATION_GATES_AND_ORACLE.md`](docs/03_VERIFICATION_GATES_AND_ORACLE.md) — автоматические гейты `G-01..G-08` и правила `PROVEN GAMEPLAY` с отрицательным контролем (`inputs: []`).
- [`docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`](docs/04_REVERSE_ROADMAP_AND_BACKLOG.md) — обратная декомпозиция и исполняемый бэклог `Stage 1 -> Stage 5`.
- [`docs/independent_verification/00_FINAL_VERDICT.md`](docs/independent_verification/00_FINAL_VERDICT.md) — независимый состязательный аудит текущего состояния (`3 PROVEN GAMEPLAY`: *Bounce Tales*, *Gravity Defied*, *Doom RPG*; `5 PROVEN INPUT_SMOKE` в меню).

---

## Архитектура Workspace (`crates/`)

```text
Rust_j2me_emulator/
├── Cargo.toml                         # Корневой workspace (release: LTO, panic = "abort")
├── AGENTS.md                          # Карта топологии и инвариантов
├── docs/                              # Канонические спецификации (00..04), аудит и архив
├── scripts/
│   ├── agent_check.sh                 # Единый быстрый гейт верификации (G-01..G-05)
│   └── generate_spec_matrix.py        # Программный инвентаризатор покрытия спецификаций
├── crates/
│   ├── j2me-core/     (~8.0k SLOC)    # ClassFile/JAR/JAD, ClassLoader, Heap, GC, Green Threads, CLDC 1.1 VM
│   ├── j2me-stdlib/   (~33.3k SLOC)   # NativeBridge, LCDUI, Game API, Nokia UI, RMS, MMAPI, M3G/Micro3D, J2SS
│   ├── j2me-wasm/     (~1.2k SLOC)    # Безопасный C-ABI мост wasm32-unknown-unknown (RefCell WasmState)
│   └── j2me-cli/      (~7.5k SLOC)    # Headless-раннер, сценарный оракул, фаззер и пакетный аудитор
└── web/
    ├── index.html                     # Браузерная оболочка эмулятора
    ├── j2me_wasm.wasm                 # Релизный WASM-бинарник (~1.82 MB / ~1.74 MiB)
    └── *.jar                          # Эталонные интеграционные ROM-архивы (не удалять)
```

---

## Реализованные подсистемы и текущие метрики

- **JVM Core (`j2me-core`)**: преддекодированный поток инструкций (`201` CLDC 1.1 опкод с `VerifyError` на невалидных опкодах, `0` `.unwrap()` на гостевых путях), кооперативный приоритетный планировщик зелёных потоков с честными мониторами и атомарным `<clinit>`, `strict_mode = true` по умолчанию и точный Mark-and-Sweep GC со слабым `string_pool` и условными рёбрами нативных пиров.
- **2D Графика & UI (`j2me-stdlib`)**: `Canvas`, `GameCanvas`, `FullCanvas`, `Sprite` (попиксельные коллизии и трансформации), `TiledLayer`, `LayerManager`, `DirectGraphics` (`ARGB8888`, `ARGB4444`, `RGB565`, полигоны), толерантный к битым CRC32 PNG-декодер (palette-swapping) и чистый Rust JPEG (`zune-jpeg`).
- **3D Растеризатор (`m3d`)**: программный Z-buffer растеризатор треугольников с перспективно-корректными UV и освещением Гуро для базового графа **JSR-184 M3G** и фиксированной математики **MascotCapsule v3** (`Util3D`, `Vector3D`, `AffineTrans`) — в процессе доведения до полного покрытия `.m3g`/`.mbac` (Stage 4).
- **Аудио (`media`) и Persistence (`rms` / `J2SS`)**: чисто клиентский синтез MIDI, декодирование PCM WAV, MP3 (`nanomp3`), AMR-NB (`amr-nb`) и `ToneControl`; бинарный экспорт/импорт `RecordStore` (RMS) и сжатых снапшотов состояния VM (`J2SS`).
- **Автоматизированные тесты**: **256 проходящих тестов** в Cargo workspace (`cargo test --workspace`, `0` ошибок).

---

## Сборка и проверка

### 1. Единый гейт разработки (Doc-First + Clippy + WASM + Unit Tests):
```bash
./scripts/agent_check.sh
```

### 2. Полный регрессионный прогон workspace:
```bash
cargo test --workspace
```

### 3. Headless-запуск `.jar` (строго в `--release` для замеров и прогонов):
```bash
cargo run --release -p j2me-cli -- web/bounce_tales.jar \
  --ticks 700 \
  --dump-dir target/audit/run \
  --audio-dump target/audit/audio.wav \
  --input "60:down:FIRE,90:up:FIRE"
```

### 4. Сборка релизного WebAssembly модуля:
```bash
cargo build -p j2me-wasm --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/j2me_wasm.wasm web/j2me_wasm.wasm
cp target/wasm32-unknown-unknown/release/j2me_wasm.wasm web/emulator.wasm
```
