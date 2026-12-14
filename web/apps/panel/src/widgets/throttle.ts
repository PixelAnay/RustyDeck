// Sends at most one message per `ms` while a slider moves; the final value always goes out on release.
export function rateLimited(send: (v: number) => void, ms = 120): { move(v: number): void; end(v: number): void } {
  let last = 0;
  return {
    move(v) {
      const t = Date.now();
      if (t - last >= ms) {
        last = t;
        send(v);
      }
    },
    end(v) {
      last = Date.now();
      send(v);
    }
  };
}
