import type { BrowserWindow } from "electron";

/** Scrolls the grid by wheel events at several speeds and reports frame times (ms). */
export async function runScrollBench(win: BrowserWindow): Promise<unknown> {
  return win.webContents.executeJavaScript(`(async () => {
    const until = async (f) => { for (let i = 0; i < 200 && !f(); i++) await new Promise(r => setTimeout(r, 50)); };
    await until(() => document.querySelector('.cell img'));
    await new Promise(r => setTimeout(r, 500));
    const grid = document.querySelector('.grid');
    const frame = () => new Promise(r => requestAnimationFrame(r));
    async function run(name, delta, frames) {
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
    const status = document.querySelector('.status')?.textContent;
    const results = [await run('slow 40px', 40, 240), await run('fast 400px', 400, 240), await run('fling 4000px', 4000, 240)];
    const slider = document.querySelector('input[type=range]');
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(slider, '90'); slider.dispatchEvent(new Event('input', { bubbles: true }));
    await frame(); await frame();
    results.push(await run('small thumbs 400px', 400, 240));
    return { status, cells: document.querySelectorAll('.cell').length, results };
  })()`);
}
