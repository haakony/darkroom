import type { BrowserWindow } from "electron";

/** Scrolls the grid by wheel events at several speeds in both layouts; reports frame and layout times (ms). */
export async function runScrollBench(win: BrowserWindow): Promise<unknown> {
  return win.webContents.executeJavaScript(`(async () => {
    const until = async (f) => { for (let i = 0; i < 200 && !f(); i++) await new Promise(r => setTimeout(r, 50)); };
    const sleep = (ms) => new Promise(r => setTimeout(r, ms));
    await until(() => document.querySelector('.cell img'));
    await sleep(500);
    const frame = () => new Promise(r => requestAnimationFrame(r));
    const key = async (k) => { window.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); await frame(); await frame(); };
    const layoutMs = () => +window.nrGrid.layoutMs.toFixed(1);
    async function run(name, delta, frames) {
      const grid = document.querySelector('.grid');
      const t = [];
      let last = performance.now();
      for (let i = 0; i < frames; i++) {
        grid.dispatchEvent(new WheelEvent('wheel', { deltaY: delta, bubbles: true, cancelable: true }));
        await frame();
        const now = performance.now(); t.push(now - last); last = now;
      }
      t.sort((a, b) => a - b);
      const q = (p) => +t[Math.floor(p * (t.length - 1))].toFixed(1);
      return { name, median: q(0.5), p95: q(0.95), max: q(1), over20ms: t.filter(x => x > 20).length, frames };
    }
    const slider = document.querySelector('input[type=range]');
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    const size = async (v) => { setter.call(slider, String(v)); slider.dispatchEvent(new Event('input', { bubbles: true })); await frame(); await frame(); };
    async function suite(kind) {
      if (window.nrGrid.kind !== kind) await key('j');
      await size(170);
      const out = { kind, layoutMs: layoutMs(), results: [] };
      out.results.push(await run('slow 40px', 40, 240), await run('fast 400px', 400, 240), await run('fling 4000px', 4000, 240));
      await key('Tab');
      out.relayoutPanelsMs = layoutMs();
      await key('Tab');
      await size(90);
      out.relayoutSmallMs = layoutMs();
      out.results.push(await run('small thumbs 400px', 400, 240));
      out.cells = document.querySelectorAll('.cell').length;
      return out;
    }
    const status = document.querySelector('.status')?.textContent;
    const first = ${JSON.stringify(process.env.NR_BENCH_ORDER ?? "")} === 'justified' ? await suite('justified') : await suite('uniform');
    const second = first.kind === 'justified' ? await suite('uniform') : await suite('justified');
    const [uniform, justified] = first.kind === 'uniform' ? [first, second] : [second, first];
    return { status, uniform, justified };
  })()`);
}
