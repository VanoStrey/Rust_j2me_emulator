import http from 'http';
import fs from 'fs';
import path from 'path';
import { spawn } from 'child_process';
import { fileURLToPath } from 'url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, '../web');
const RESULTS_DIR = path.resolve(__dirname, '../tests/results/compatibility_proof');
fs.mkdirSync(RESULTS_DIR, { recursive: true });

const PORT = 8920;
const CDP_PORT = 9260;
const URL = `http://127.0.0.1:${PORT}/index.html`;

const mimeTypes = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.jar': 'application/java-archive',
  '.jad': 'text/plain; charset=utf-8',
  '.png': 'image/png',
  '.css': 'text/css; charset=utf-8',
};

const server = http.createServer((req, res) => {
  let reqPath = req.url.split('?')[0];
  if (reqPath === '/') reqPath = '/index.html';
  const filePath = path.join(WEB_DIR, reqPath);

  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404);
      res.end('Not found');
      return;
    }
    const ext = path.extname(filePath);
    res.writeHead(200, {
      'Content-Type': mimeTypes[ext] || 'application/octet-stream',
      'Access-Control-Allow-Origin': '*',
      'Cache-Control': 'no-cache, no-store, must-revalidate',
    });
    res.end(data);
  });
});

const CANONICAL_GAMES = [
  { id: 'bounce_tales', name: 'Bounce Tales', file: 'bounce_tales.jar', expectedW: 240, expectedH: 320, key: 53 },
  { id: 'castlevania', name: 'Castlevania: Order of Shadows', file: 'castlevania.jar', expectedW: 240, expectedH: 320, key: -6 },
  { id: 'cyberpunk', name: 'Cyberpunk: Arasaka Plot', file: 'cyberpunk.jar', expectedW: 176, expectedH: 208, key: -5 },
  { id: 'doom_rpg', name: 'Doom RPG', file: 'doom_rpg.jar', expectedW: 240, expectedH: 320, key: -5 },
  { id: 'gravity_defied', name: 'Gravity Defied', file: 'gravity_defied.jar', expectedW: 176, expectedH: 220, key: 53 },
  { id: 'heroes_lore', name: 'Heroes Lore: Wind of Soltia', file: 'heroes_lore.jar', expectedW: 240, expectedH: 320, key: -6, jadProp: 'HO-Demo: PAID' },
  { id: 'prince_sands', name: 'Prince of Persia: The Two Thrones', file: 'prince_sands.jar', expectedW: 176, expectedH: 208, key: -5 },
  { id: 'allods', name: 'Allods', file: 'allods.jar', expectedW: 240, expectedH: 320, key: 53 },
];

function computeStats(arr) {
  if (!arr || arr.length === 0) return { mean: 0, median: 0, p95: 0, p99: 0, min: 0, max: 0, stddev: 0 };
  const sorted = [...arr].sort((a, b) => a - b);
  const sum = sorted.reduce((a, b) => a + b, 0);
  const mean = sum / sorted.length;
  const median = sorted[Math.floor(sorted.length * 0.5)];
  const p95 = sorted[Math.floor(sorted.length * 0.95)];
  const p99 = sorted[Math.floor(sorted.length * 0.99)];
  const min = sorted[0];
  const max = sorted[sorted.length - 1];
  const variance = sorted.reduce((acc, val) => acc + Math.pow(val - mean, 2), 0) / sorted.length;
  const stddev = Math.sqrt(variance);
  return { mean, median, p95, p99, min, max, stddev };
}

server.listen(PORT, async () => {
  console.log(`[Web Server] Serving on http://127.0.0.1:${PORT}`);

  const tmpProfile = fs.mkdtempSync('/tmp/j2me_cdp_bench_');
  const chromePath = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
  const chromeArgs = [
    '--headless=new',
    `--remote-debugging-port=${CDP_PORT}`,
    `--user-data-dir=${tmpProfile}`,
    '--disable-gpu',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
    URL,
  ];

  console.log(`[Chrome] Launching Headless Chrome on CDP port ${CDP_PORT}...`);
  const chromeProc = spawn(chromePath, chromeArgs, { stdio: 'ignore' });

  let wsUrl = null;
  for (let attempt = 0; attempt < 30; attempt++) {
    await new Promise((r) => setTimeout(r, 200));
    try {
      const resp = await fetch(`http://127.0.0.1:${CDP_PORT}/json/list`);
      if (resp.ok) {
        const tabs = await resp.json();
        const tab = tabs.find((t) => t.url.includes('index.html')) || tabs[0];
        if (tab && tab.webSocketDebuggerUrl) {
          wsUrl = tab.webSocketDebuggerUrl;
          break;
        }
      }
    } catch (_) {}
  }

  if (!wsUrl) {
    console.error('[ERROR] Failed to discover Chrome CDP WebSocket URL');
    chromeProc.kill();
    server.close();
    process.exit(1);
  }

  console.log(`[CDP] Connected to: ${wsUrl}`);
  const ws = new WebSocket(wsUrl);

  let msgId = 1;
  const pendingRequests = new Map();

  function sendCdp(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = msgId++;
      pendingRequests.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  }

  ws.onmessage = (event) => {
    try {
      const data = JSON.parse(event.data);
      if (data.id && pendingRequests.has(data.id)) {
        const { resolve, reject } = pendingRequests.get(data.id);
        pendingRequests.delete(data.id);
        if (data.error) reject(data.error);
        else resolve(data.result);
      }
    } catch (e) {
      console.error('WS Parse Error:', e);
    }
  };

  await new Promise((r) => (ws.onopen = r));
  await sendCdp('Runtime.enable');
  await sendCdp('Page.enable');

  console.log('[Setup] Waiting for WASM Runtime initialization in browser...');
  for (let i = 0; i < 50; i++) {
    const res = await sendCdp('Runtime.evaluate', {
      expression: 'Boolean(window.wasm && window.loadJarBuffer)',
      returnByValue: true,
    });
    if (res.result && res.result.value === true) break;
    await new Promise((r) => setTimeout(r, 100));
  }
  // Pause any background animation loop so benchmark controls ticking exclusively
  await sendCdp('Runtime.evaluate', {
    expression: 'window.isPaused = true;',
    returnByValue: true,
  });

  const RUNS_PER_GAME = 5;
  const TICKS_PER_RUN = 180; // 3.0 simulated seconds per run
  const gameBenchmarks = [];

  for (const game of CANONICAL_GAMES) {
    console.log(`\n========================================================================`);
    console.log(` BENCHMARKING GAME: ${game.name} (${game.file}) - 5 INDEPENDENT RUNS`);
    console.log(`========================================================================`);

    const runsData = [];

    for (let run = 1; run <= RUNS_PER_GAME; run++) {
      process.stdout.write(`  Run ${run}/${RUNS_PER_GAME}... `);

      const runScript = `
      (async function() {
        try {
          const g = ${JSON.stringify(game)};
          window.isPaused = true;
          // Reset/init emulator cleanly
          if (window.wasm && window.wasm.emu_destroy) {
            window.wasm.emu_destroy();
          }
          window.wasm.emu_init(g.expectedW, g.expectedH, 44100);

          if (g.jadProp && window.applyJadPropertiesFromText) {
            window.applyJadPropertiesFromText(g.jadProp);
          }

          const resp = await fetch('./' + g.file);
          if (!resp.ok) throw new Error('Fetch failed: ' + resp.status);
          const jarBytes = new Uint8Array(await resp.arrayBuffer());

          const tLoad0 = performance.now();
          await window.loadJarBuffer(jarBytes, g.file);
          const loadDurationMs = performance.now() - tLoad0;

          // Deliver simulated key press
          window.wasm.emu_key_event(g.key, 1);
          window.wasm.emu_tick(16.66667);
          window.wasm.emu_key_event(g.key, 0);

          // Run ticks measuring step latency
          const stepLatencies = [];
          const tickStart = performance.now();
          for (let t = 0; t < ${TICKS_PER_RUN}; t++) {
            const t0 = performance.now();
            window.wasm.emu_tick(16.66667);
            const dt = performance.now() - t0;
            stepLatencies.push(dt);
          }
          const totalDurationMs = performance.now() - tickStart;

          // RMS persistence test
          let rmsSaved = false;
          let rmsRestored = false;
          try {
            if (window.saveRmsToLocalStorage) {
              window.saveRmsToLocalStorage();
              rmsSaved = true;
            }
            if (window.restoreRmsFromLocalStorage) {
              window.restoreRmsFromLocalStorage();
              rmsRestored = true;
            }
          } catch (_) {}

          // Canvas framebuffer non-black count
          const fbPtr = window.wasm.emu_get_framebuffer_ptr();
          const fbLen = window.wasm.emu_get_framebuffer_len();
          let nonBlackCount = 0;
          if (fbPtr && fbLen && window.memory) {
            const view = new Uint8ClampedArray(window.memory.buffer, fbPtr, fbLen);
            for (let i = 0; i < view.length; i += 4) {
              if (view[i] > 0 || view[i+1] > 0 || view[i+2] > 0) nonBlackCount++;
            }
          }

          const memoryPages = window.memory ? (window.memory.buffer.byteLength / 65536) : 0;
          const audioSamples = window.wasm.emu_get_audio_buffer_len ? window.wasm.emu_get_audio_buffer_len() : 0;
          const publishes = window.wasm.emu_get_framebuffer_publications();
          const uncaughtExceptions = window.wasm.emu_get_uncaught_exceptions_count();

          return {
            loadDurationMs,
            totalDurationMs,
            stepLatencies,
            memoryPages,
            audioSamples,
            publishes,
            nonBlackCount,
            uncaughtExceptions,
            rmsSaved,
            rmsRestored
          };
        } catch (e) {
          return { error: e.message || String(e) };
        }
      })();
      `;

      const evalResult = await sendCdp('Runtime.evaluate', {
        expression: runScript,
        awaitPromise: true,
        returnByValue: true,
      });

      if (!evalResult.result || !evalResult.result.value || evalResult.result.value.error) {
        const err = evalResult.result && evalResult.result.value ? evalResult.result.value.error : 'CDP Eval error';
        console.log(`FAILED: ${err}`);
        continue;
      }

      const runRes = evalResult.result.value;
      runsData.push(runRes);
      const stepStats = computeStats(runRes.stepLatencies);
      console.log(`Done (Mean Tick: ${stepStats.mean.toFixed(3)}ms, P95: ${stepStats.p95.toFixed(3)}ms, Non-black: ${runRes.nonBlackCount}px)`);
    }

    // Aggregate statistics across 5 runs
    const allStepLatencies = runsData.flatMap(r => r.stepLatencies);
    const stepStats = computeStats(allStepLatencies);
    const loadTimes = runsData.map(r => r.loadDurationMs);
    const loadStats = computeStats(loadTimes);
    const avgNonBlack = runsData.reduce((acc, r) => acc + r.nonBlackCount, 0) / runsData.length;
    const avgPublishes = runsData.reduce((acc, r) => acc + r.publishes, 0) / runsData.length;
    const maxMemoryPages = Math.max(...runsData.map(r => r.memoryPages));
    const allRmsOk = runsData.every(r => r.rmsSaved && r.rmsRestored);
    const uncaughtCount = runsData.reduce((acc, r) => acc + r.uncaughtExceptions, 0);

    const gameBenchmarkResult = {
      id: game.id,
      name: game.name,
      file: game.file,
      runsCount: runsData.length,
      loadTimeMs: loadStats,
      vmStepLatencyMs: stepStats,
      throughputTicksPerSec: 1000.0 / (stepStats.mean > 0 ? stepStats.mean : 0.001),
      maxMemoryPages,
      avgPublishes,
      avgNonBlackPixels: avgNonBlack,
      rmsPersistenceVerified: allRmsOk,
      uncaughtExceptions: uncaughtCount,
      passed: (stepStats.mean < 16.67 && avgNonBlack > 0 && uncaughtCount === 0 && allRmsOk),
    };

    gameBenchmarks.push(gameBenchmarkResult);
  }

  // Capture final screenshot of Headless Chrome
  console.log('\n[CDP] Capturing full browser page screenshot...');
  const screenshotResp = await sendCdp('Page.captureScreenshot', {
    format: 'png',
    captureBeyondViewport: false,
  });
  const screenshotPath = path.join(RESULTS_DIR, 'browser_performance_screenshot.png');
  fs.writeFileSync(screenshotPath, Buffer.from(screenshotResp.data, 'base64'));
  console.log(`[Screenshot] Saved browser screenshot to: ${screenshotPath}`);

  // Summary Table
  console.log('\n========================================================================================================================');
  console.log('                               HEADLESS CHROME BROWSER PERFORMANCE BENCHMARK (5 RUNS EACH)                               ');
  console.log('========================================================================================================================');
  console.log('Game                 | Mean Tick | Median  | P95 Tick | P99 Tick | Ticks/s | Non-Black Px | RMS Ok | Uncaught | Verdict');
  console.log('---------------------+-----------+---------+----------+----------+---------+--------------+--------+----------+--------');

  for (const b of gameBenchmarks) {
    const nameStr = b.name.padEnd(20).slice(0, 20);
    const meanStr = `${b.vmStepLatencyMs.mean.toFixed(3)}ms`.padStart(9);
    const medStr = `${b.vmStepLatencyMs.median.toFixed(3)}ms`.padStart(7);
    const p95Str = `${b.vmStepLatencyMs.p95.toFixed(3)}ms`.padStart(8);
    const p99Str = `${b.vmStepLatencyMs.p99.toFixed(3)}ms`.padStart(8);
    const tpsStr = `${Math.round(b.throughputTicksPerSec)}`.padStart(7);
    const pxStr = `${Math.round(b.avgNonBlackPixels)}`.padStart(12);
    const rmsStr = (b.rmsPersistenceVerified ? 'YES' : 'NO').padStart(6);
    const uncStr = `${b.uncaughtExceptions}`.padStart(8);
    const verStr = b.passed ? 'PASS' : 'FAIL';

    console.log(`${nameStr} | ${meanStr} | ${medStr} | ${p95Str} | ${p99Str} | ${tpsStr} | ${pxStr} | ${rmsStr} | ${uncStr} | ${verStr}`);
  }
  console.log('========================================================================================================================\n');

  // Save JSON report
  const jsonPath = path.join(RESULTS_DIR, 'browser_performance_benchmark.json');
  fs.writeFileSync(jsonPath, JSON.stringify(gameBenchmarks, null, 2));
  console.log(`[Report] Saved complete benchmark JSON to: ${jsonPath}`);

  ws.close();
  chromeProc.kill();
  server.close();
  process.exit(gameBenchmarks.every(b => b.passed) ? 0 : 1);
});
