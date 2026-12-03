import { spawn, type ChildProcess } from "node:child_process";

/** Time nr-core gets after SIGTERM to finish requests and flush sidecar writes (its own flush is capped at 10 s). */
export const STOP_GRACE_MS = 12_000;

/** The nr-core child process: start, wait for its ready line, report crashes, stop with a bounded wait. */
export class Core {
  private child: ChildProcess | null = null;
  private exited: Promise<void> = Promise.resolve();
  private tail: string[] = [];
  private stopping = false;

  get running(): boolean {
    return this.child !== null;
  }

  /** Last lines nr-core wrote to stderr, for error dialogs. */
  stderrTail(): string {
    return this.tail.join("\n").replace(/\x1b\[[0-9;]*m/g, "");
  }

  /** Resolves with the port once nr-core prints its ready line; `onCrash` fires if it exits later on its own. */
  start(bin: string, args: string[], env: NodeJS.ProcessEnv, onCrash: (why: string) => void): Promise<number> {
    return new Promise((resolve, reject) => {
      const child = spawn(bin, args, { env: { ...env, NR_STDIN_SHUTDOWN: "1" }, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
      this.child = child;
      let ready = false;
      let out = "";
      let err = "";
      this.exited = new Promise((done) => child.once("exit", () => done()));
      child.stdout!.on("data", (d: Buffer) => {
        if (ready) return;
        out += d.toString();
        const m = /NR_CORE_READY (\{.*\})/.exec(out);
        if (m) {
          ready = true;
          resolve(JSON.parse(m[1]).port);
        }
      });
      child.stderr!.on("data", (d: Buffer) => {
        process.stderr.write(d);
        err += d.toString();
        const lines = err.split("\n");
        err = lines.pop() ?? "";
        this.tail = this.tail.concat(lines).slice(-12);
      });
      child.on("error", (e) => {
        this.child = null;
        reject(new Error(`nr-core could not be started (${bin}): ${e.message}`));
      });
      child.on("exit", (code, signal) => {
        this.child = null;
        const why = `nr-core exited with ${signal ?? `code ${code}`}`;
        if (!ready) reject(new Error(`${why}\n\n${this.stderrTail()}`.trim()));
        else if (!this.stopping) onCrash(why);
      });
    });
  }

  /** Closes stdin (and sends SIGTERM off Windows), then SIGKILL after STOP_GRACE_MS; resolves once the process is gone. */
  async stop(): Promise<{ ms: number; killed: boolean }> {
    const t0 = Date.now();
    const child = this.child;
    if (!child) return { ms: 0, killed: false };
    this.stopping = true;
    let killed = false;
    // Closing stdin asks the core to stop on every OS; SIGTERM is a hard stop on Windows.
    child.stdin?.end();
    if (process.platform !== "win32") child.kill("SIGTERM");
    const timer = setTimeout(() => {
      killed = true;
      child.kill("SIGKILL");
    }, STOP_GRACE_MS);
    await this.exited;
    clearTimeout(timer);
    return { ms: Date.now() - t0, killed };
  }

  /** Last resort when the shell itself exits without the quit sequence. */
  killNow(): void {
    this.child?.kill("SIGKILL");
  }
}
