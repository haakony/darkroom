/** Per slot (one photo): one request in flight, later ones replace the waiting one, newest wins. */
export class LatestQueue<Req, Res> {
  private slots = new Map<string, { busy: boolean; waiting: { req: Req; seq: number } | null; shown: number }>();
  private seq = 0;

  constructor(
    private run: (req: Req) => Promise<Res>,
    private deliver: (req: Req, res: Res, slot: string) => void,
    private fail: (req: Req, err: unknown, slot: string) => void = () => {},
  ) {}

  /** Queues `req` for `slot`; returns its sequence number. */
  push(slot: string, req: Req): number {
    const seq = ++this.seq;
    let s = this.slots.get(slot);
    if (!s) this.slots.set(slot, (s = { busy: false, waiting: null, shown: 0 }));
    if (s.busy) s.waiting = { req, seq };
    else this.start(slot, req, seq);
    return seq;
  }

  /** Drops the waiting request of a slot and ignores the result of the one in flight. */
  cancel(slot: string) {
    const s = this.slots.get(slot);
    if (!s) return;
    s.waiting = null;
    s.shown = this.seq;
  }

  busy(slot?: string): boolean {
    if (slot !== undefined) return !!this.slots.get(slot)?.busy;
    return [...this.slots.values()].some((s) => s.busy);
  }

  private start(slot: string, req: Req, seq: number) {
    const s = this.slots.get(slot)!;
    s.busy = true;
    const done = (ok: boolean, v: unknown) => {
      s.busy = false;
      if (seq > s.shown) {
        if (ok) {
          s.shown = seq;
          this.deliver(req, v as Res, slot);
        } else this.fail(req, v, slot);
      }
      const next = s.waiting;
      s.waiting = null;
      if (next) this.start(slot, next.req, next.seq);
      else if (this.slots.get(slot) === s) this.slots.delete(slot);
    };
    this.run(req).then(
      (v) => done(true, v),
      (e) => done(false, e),
    );
  }
}
