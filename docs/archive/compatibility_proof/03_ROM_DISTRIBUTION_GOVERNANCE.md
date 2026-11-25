> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 03. ROM Distribution Governance & Legal Compliance
## Shutdown of Commercial ROM Endpoints & Bring-Your-Own-ROM (BYOR) Architecture

---

## 1. Regulatory Context & Intellectual Property Compliance

Mobile games created for the J2ME platform between 2000 and 2012 remain protected by copyright law and intellectual property rights held by publishers (Square Enix, Konami, Electronic Arts, Gameloft, Ubisoft, HeroCraft, id Software, etc.).

Hosting public directories permitting direct HTTP downloads of full commercial game archives (`.jar`) exposes the platform to DMCA takedown notices, publisher litigation, and hosting termination.

---

## 2. Technical Remediation: Public ROM Distribution Shutdown

### 2.1. Strict Homebrew / Demo Allowlist
Public ROM downloads from `/roms/*` are restricted to an immutable allowlist containing only homebrew utilities and royalty-free demonstration binaries:
```rust
pub fn is_allowed_public_rom(rom_path: &str) -> bool {
    let filename = rom_path.split('/').last().unwrap_or("").to_ascii_lowercase();
    matches!(
        filename.as_str(),
        "sample.jar" | "test.jar" | "homebrew_demo.jar"
    )
}
```

### 2.2. Commercial Game Requests Blocked with HTTP 403 Forbidden
Any HTTP request attempting to access a commercial game archive (e.g. `/roms/cyberpunk.jar`, `/roms/god_of_war.jar`, `/roms/allods.jar`, or directory traversal attempts into `/roms/Games/`) is intercepted and rejected:
- **HTTP Status**: 403 Forbidden
- **Response Payload**:
  ```json
  {
    "error": "Forbidden: Commercial game archives are not publicly distributable. Use Bring-Your-Own-ROM (BYOR) in the client player."
  }
  ```

### 2.3. Client-Side Bring-Your-Own-ROM (BYOR) Flow
In the web player interface:
1. Users provide their legally acquired `.jar` file by drag-and-dropping it onto the emulator phone frame or selecting it via the file browser dialog.
2. The file is read directly in the browser via the HTML5 `FileReader` API as an `ArrayBuffer`.
3. The bytes are passed directly into the WebAssembly linear memory (`window.loadJarBuffer()`).
4. **No commercial binary is ever uploaded to or stored on the server.** The game executes 100% locally on the user's CPU.

---

## 3. Automated Verification

The shutdown of commercial distribution is verified by:
1. `util::tests::test_is_allowed_public_rom` in `server_rust` (rejects `cyberpunk.jar`, `bounce_tales.jar`, `allods.jar`, etc.).
2. `scripts/test_security.py` in `j2me_market` (verifies HTTP 403 Forbidden on `/roms/cyberpunk.jar`, `/roms/bounce_tales.jar`, `/roms/allods.jar`, `/roms/god_of_war.jar`).
3. Verification that directory listing of `/roms/` returns 404/403.
