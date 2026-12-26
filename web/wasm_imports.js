/**
 * Shared WebAssembly import factory for Rust J2ME web harnesses.
 *
 * Fresh `j2me_wasm.wasm` builds import `env.jit_call_i64` for the optional
 * Tier-1 JVM-to-WASM JIT trampoline. Returning the packed deoptimization
 * sentinel (`1n << 32n`) safely falls back to the interpreter in standalone
 * harnesses (`index.html`, `compare.html`, `test_runner.html`) without
 * triggering a `WebAssembly.LinkError`.
 */
(function (globalScope) {
  "use strict";

  const JIT_DEOPT_SENTINEL = 1n << 32n;

  /**
   * Creates the `importObject` passed to `WebAssembly.instantiate*`.
   * @param {Record<string, unknown>} [extraEnv] Optional overrides merged into `env`.
   * @returns {{ env: Record<string, unknown> }}
   */
  function createJ2meWasmImports(extraEnv) {
    const env = {
      jit_call_i64: (_slot, _a0, _a1, _a2, _a3, _a4, _a5) => JIT_DEOPT_SENTINEL,
    };
    if (extraEnv && typeof extraEnv === "object") {
      Object.assign(env, extraEnv);
    }
    return { env };
  }

  globalScope.createJ2meWasmImports = createJ2meWasmImports;
})(typeof window !== "undefined" ? window : globalThis);
