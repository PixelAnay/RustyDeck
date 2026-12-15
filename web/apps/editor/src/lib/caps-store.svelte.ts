// The agent's `caps` topic, read once for the whole editor. Components read `capsStore.caps`; the Layout page
// starts the one subscription with `useCaps()` (demo and live agents both publish the topic).
import { agent } from './agent.svelte';
import { CAPS_TOPIC, parseCaps, type Capability } from './capabilities';

class CapsStore {
  /** `null` until the agent has published the topic, so nothing claims a state it does not know. */
  caps = $state.raw<Capability[] | null>(null);
}

export const capsStore = new CapsStore();

/** Call during component setup. Follows the current agent connection and clears the list when it goes away. */
export function useCaps(): void {
  $effect(() => {
    if (agent.status !== 'ready') {
      capsStore.caps = null;
      return;
    }
    const stop = agent.hub.watch(CAPS_TOPIC, (view) => {
      capsStore.caps = parseCaps(view.data);
    });
    return () => {
      stop();
      capsStore.caps = null;
    };
  });
}
