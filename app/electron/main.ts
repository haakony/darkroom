import { app, BrowserWindow, dialog, ipcMain, session, shell } from "electron";
import { spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runScrollBench } from "./bench.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const appDir = path.resolve(here, "..", "..");
const exe = process.platform === "win32" ? "nr-core.exe" : "nr-core";
const shot = process.env.NR_SHOT;
const bench = process.env.NR_BENCH === "1" || !!shot;
// Bench and shot runs start from default preferences and leave the real profile untouched.
const scratchSession = bench ? mkdtempSync(path.join(os.tmpdir(), "nr-session-")) : null;
if (scratchSession) app.setPath("sessionData", scratchSession);
let core: ChildProcess | null = null;

function corePaths() {
  if (app.isPackaged) {
    return { bin: path.join(process.resourcesPath, exe), ui: path.join(process.resourcesPath, "ui") };
  }
  const bin = ["release", "debug"].map((p) => path.join(appDir, "..", "target", p, exe)).find(existsSync);
  if (!bin) throw new Error("nr-core is not built; run `cargo build --release -p nr-server` first");
  return { bin, ui: path.join(appDir, "ui", "dist") };
}

function startCore(catalog: string, token: string): Promise<number> {
  const { bin, ui } = corePaths();
  return new Promise((resolve, reject) => {
    const child = spawn(bin, ["--catalog", catalog, "--ui", ui], {
      env: { ...process.env, NR_TOKEN: token },
      stdio: ["ignore", "pipe", "inherit"],
    });
    core = child;
    let buf = "";
    child.stdout!.on("data", (d: Buffer) => {
      buf += d.toString();
      const m = /NR_CORE_READY (\{.*\})/.exec(buf);
      if (m) resolve(JSON.parse(m[1]).port);
    });
    child.on("exit", (code) => {
      core = null;
      reject(new Error(`nr-core exited with ${code}`));
      if (!bench) app.quit();
    });
  });
}

async function main() {
  await app.whenReady();
  const catalog = process.env.NR_CATALOG ?? path.join(app.getPath("userData"), "catalog");
  const token = randomBytes(16).toString("hex");
  const port = await startCore(catalog, token);
  const origin = `http://127.0.0.1:${port}`;
  if (bench) console.log(`bench: core on ${origin}`);

  const win = new BrowserWindow({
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
  win.webContents.on("will-navigate", (e, url) => {
    if (!url.startsWith(origin)) e.preventDefault();
  });
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/.test(url)) shell.openExternal(url);
    return { action: "deny" };
  });
  if (!bench) win.once("ready-to-show", () => win.show());

  ipcMain.handle("nr:pick-folder", async () => {
    const r = await dialog.showOpenDialog(win, { properties: ["openDirectory", "multiSelections"] });
    return r.canceled ? [] : r.filePaths;
  });
  ipcMain.handle("nr:pick-file", async () => {
    const r = await dialog.showOpenDialog(win, { properties: ["openFile"] });
    return r.canceled ? null : r.filePaths[0];
  });
  ipcMain.handle("nr:reveal", (_e, p: string) => shell.showItemInFolder(p));

  if (bench) win.webContents.setFrameRate(60);
  // Image tiers are cached forever by URL; start each run clean so edits from earlier runs show.
  await session.defaultSession.clearCache();
  await session.defaultSession.cookies.set({ url: origin, name: "nr_token", value: token, httpOnly: true, sameSite: "strict" });
  await win.loadURL(`${origin}/${process.env.NR_SHOT_HASH ?? ""}`);
  if (shot) {
    await win.webContents.executeJavaScript(
      "new Promise(r => { const s = Date.now(); const t = setInterval(() => (document.querySelector('img')?.complete || Date.now() - s > 10000) && (clearInterval(t), setTimeout(r, 1500)), 100); })",
    );
    // NR_SHOT_JS runs in the page before the capture, e.g. to open a view or press keys.
    if (process.env.NR_SHOT_JS) {
      await win.webContents.executeJavaScript(`(async () => { ${process.env.NR_SHOT_JS} })()`);
      await new Promise((r) => setTimeout(r, 1500));
    }
    writeFileSync(shot, (await win.webContents.capturePage()).toPNG());
    app.quit();
  } else if (bench) {
    console.log("bench: page loaded");
    console.log(JSON.stringify(await runScrollBench(win), null, 2));
    app.quit();
  }
}

app.on("window-all-closed", () => app.quit());
app.on("will-quit", () => {
  core?.kill();
  if (scratchSession) rmSync(scratchSession, { recursive: true, force: true });
});
main().catch((e) => {
  console.error(e);
  if (!bench) dialog.showErrorBox("Negative Room could not start", String(e?.message ?? e));
  app.exit(1);
});
