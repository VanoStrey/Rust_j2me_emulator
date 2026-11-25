> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 10. Next Engineering Roadmap
## Strategic Priorities, Production Hardening & Future Milestones

---

## 1. Prioritized Engineering Milestones

### Milestone 1: Automated Differential CI with Headless FreeJ2ME (P0)
- **Objective**: Integrate a headless FreeJ2ME container into GitHub Actions CI to run differential frame comparison (`SSIM > 0.95`) on every pull request.
- **Key Deliverables**:
  - Containerized FreeJ2ME headless runner.
  - Automated diff report with image diff overlays for visual regressions.
  - Fail CI on visual drift > 5% on canonical title checkpoints.

### Milestone 2: WebGPU Acceleration for LCDUI & M3G (P1)
- **Objective**: Transition framebuffer blitting and Nokia DirectGraphics alpha blending to WebGPU / WebGL2 compute shaders.
- **Key Deliverables**:
  - WebGPU canvas context backend in `j2me_wasm.js`.
  - Zero CPU copy blitting using WebGPU texture imports from WASM memory.
  - Hardware accelerated perspective polygon rasterizer for JSR 184 (M3G).

### Milestone 3: WebAssembly SIMD Optimization (P1)
- **Objective**: Enable WebAssembly Fixed-Width SIMD (`simd128`) for vector math, pixel blending, and sound mixing.
- **Target Performance**:
  - 2x throughput on Gravity Defied physics calculations.
  - 3x throughput on Castlevania tilemap alpha blending.

### Milestone 4: Offline PWA & Service Worker Storage (P2)
- **Objective**: Full Progressive Web App (PWA) offline support for J2ME Market.
- **Key Deliverables**:
  - Service Worker caching of emulator core, WebAssembly runtime, and user BYOR library.
  - IndexedDB storage for offline game save states and custom keybindings.
  - Installable desktop/mobile home-screen web application.

### Milestone 5: Multiplayer Synchronization Bridge (P2)
- **Objective**: Emulate local Bluetooth/Socket multiplayer over WebRTC data channels.
- **Key Deliverables**:
  - Virtual JSR 82 / GCIO socket bridge over WebRTC.
  - Peer-to-peer room matchmaking for 2-player classic J2ME games.
