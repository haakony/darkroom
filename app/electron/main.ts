import { app, BrowserWindow, dialog, ipcMain, session, shell } from "electron";
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runScrollBench } from "./bench.js";
import { Core } from "./core.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const appDir = path.resolve(here, "..", "..");
const exe = process.platform === "win32" ? "nr-core.exe" : "nr-core";
const shot = process.env.NR_SHOT;
const bench = process.env.NR_BENCH === "1" || !!shot;
// Bench and shot runs start from default preferences and leave the real profile untouched.
const scratchSession = bench ? mkdtempSync(path.join(os.tmpdir(), "nr-session-")) : null;
if (scratchSession) app.setPath("sessionData", scratchSession);
const core = new Core();
let win: BrowserWindow | null = null;
let quitting = false;

/** Packaged builds keep nr-core, the UI and the face models in resources/ (see electron-builder.yml). */
function corePaths() {
  if (app.isPackaged) {
    return { bin: path.join(process.resourcesPath, exe), ui: path.join(process.resourcesPath, "ui") };
  }
  const bin = ["release", "debug"].map((p) => path.join(appDir, "..", "target", p, exe)).find(existsSync);
  if (!bin) throw new Error("nr-core is not built; run `cargo build --release -p nr-server` first");
  return { bin, ui: path.join(appDir, "ui", "dist") };
}

/** Same-origin app code; map styles, tiles and glyphs from any https host (the style URL is a setting). */
function csp(origin: string) {
  const ws = origin.replace(/^http/, "ws");
  return [
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob: https:",
    "font-src 'self' data:",
    `connect-src 'self' ${ws} https:`,
    "worker-src 'self' blob:",
    "child-src 'self' blob:",
    "frame-src 'none'",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'none'",
  ].join("; ");
}

function fail(title: string, message: string) {
  console.error(`${title}: ${message}`);
  if (!bench) dialog.showErrorBox(title, message);
}

function coreCrashed(why: string) {
  if (quitting) return;
  fail("Negative Room stopped", `The photo library service stopped unexpectedly (${why}).\n\n${core.stderrTail()}`.trim());
  app.exit(1);
}

async function main() {
  await app.whenReady();
  const catalog = process.env.NR_CATALOG ?? path.join(app.getPath("userData"), "catalog");
  const token = randomBytes(16).toString("hex");
  const { bin, ui } = corePaths();
  const port = await core.start(bin, ["--catalog", catalog, "--ui", ui], { ...process.env, NR_TOKEN: token }, coreCrashed);
  const origin = `http://127.0.0.1:${port}`;
  if (bench) console.log(`bench: core on ${origin}`);

  const policy = csp(origin);
  session.defaultSession.webRequest.onHeadersReceived({ urls: [`${origin}/*`] }, (d, done) => {
    done({ responseHeaders: { ...d.responseHeaders, "Content-Security-Policy": [policy] } });
  });
  const allowed = new Set(["clipboard-sanitized-write", "fullscreen"]);
  session.defaultSession.setPermissionRequestHandler((_wc, perm, cb) => cb(allowed.has(perm)));

  win = new BrowserWindow({
    width: Number(process.env.NR_SHOT_SIZE?.split("x")[0] ?? 1600),
    height: Number(process.env.NR_SHOT_SIZE?.split("x")[1] ?? 1000),
    show: false,
    backgroundColor: "#1b1b1c",
    title: "Negative Room",
    webPreferences: {
      preload: path.join(here, "preload.cjs"),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      backgroundThrottling: !bench,
      offscreen: bench,
    },
  });
  const w = win;
  w.on("closed", () => (win = null));
  w.webContents.on("will-navigate", (e, url) => {
    if (!url.startsWith(origin)) e.preventDefault();
  });
  w.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/.test(url)) shell.openExternal(url);
    return { action: "deny" };
  });
  if (!bench) w.once("ready-to-show", () => w.show());

  ipcMain.handle("nr:pick-folder", async () => {
    const r = await dialog.showOpenDialog(w, { properties: ["openDirectory", "multiSelections"] });
    return r.canceled ? [] : r.filePaths;
  });
  ipcMain.handle("nr:pick-file", async () => {
    const r = await dialog.showOpenDialog(w, { properties: ["openFile"] });
    return r.canceled ? null : r.filePaths[0];
  });
  ipcMain.handle("nr:reveal", (_e, p: string) => shell.showItemInFolder(p));

  if (bench) w.webContents.setFrameRate(60);
  // Image tiers are cached forever by URL; start each run clean so edits from earlier runs show.
  await session.defaultSession.clearCache();
  await session.defaultSession.cookies.set({ url: origin, name: "nr_token", value: token, httpOnly: true, sameSite: "strict" });
  await w.loadURL(`${origin}/${process.env.NR_SHOT_HASH ?? ""}`);
  if (shot) {
    await w.webContents.executeJavaScript(
      "new Promise(r => { const s = Date.now(); const t = setInterval(() => (document.querySelector('img')?.complete || Date.now() - s > 10000) && (clearInterval(t), setTimeout(r, 1500)), 100); })",
    );
    // NR_SHOT_JS runs in the page before the capture, e.g. to open a view or press keys.
    if (process.env.NR_SHOT_JS) {
      await w.webContents.executeJavaScript(`(async () => { ${process.env.NR_SHOT_JS} })()`);
      await new Promise((r) => setTimeout(r, 1500));
    }
    writeFileSync(shot, (await w.webContents.capturePage()).toPNG());
    app.quit();
  } else if (bench) {
    console.log("bench: page loaded");
    console.log(JSON.stringify(await runScrollBench(w), null, 2));
    app.quit();
  }
}

// One app per profile: a second launch focuses the first window. Bench and shot runs skip the lock.
if (!bench && !app.requestSingleInstanceLock()) {
  app.exit(0);
} else {
  app.on("second-instance", () => {
    console.log("second instance: focusing the window");
    if (!win) return;
    if (win.isMinimized()) win.restore();
    win.show();
    win.focus();
  });
  // Bench and shot runs must never sit behind a hidden error dialog.
  if (bench) process.on("uncaughtException", (e) => (console.error(e), app.exit(1)));
  app.on("window-all-closed", () => app.quit());
  // Quit (window close, Cmd/Ctrl+Q, bench end) waits for nr-core to stop so its sidecar writes are flushed.
  app.on("before-quit", (e) => {
    if (!core.running) return;
    e.preventDefault();
    if (quitting) return;
    quitting = true;
    const t0 = Date.now();
    for (const w of BrowserWindow.getAllWindows()) w.destroy();
    void core.stop().then(({ ms, killed }) => {
      console.log(`quit: nr-core stopped in ${ms} ms${killed ? " (killed after the grace period)" : ""}`);
      console.log(`quit: shell exiting ${Date.now() - t0} ms after quit`);
      app.quit();
    });
  });
  app.on("will-quit", () => {
    core.killNow();
    // Chromium may still be writing here; a leftover temp folder is better than a hang.
    if (scratchSession) {
      try {
        rmSync(scratchSession, { recursive: true, force: true, maxRetries: 2 });
      } catch (e) {
        console.error(`could not remove ${scratchSession}: ${e}`);
      }
    }
  });
  for (const sig of ["SIGINT", "SIGTERM"] as const) process.on(sig, () => app.quit());
  main().catch((e) => {
    if (quitting) return; // closed during startup
    fail("Negative Room could not start", String(e?.message ?? e));
    core.killNow();
    app.exit(1);
  });
}
