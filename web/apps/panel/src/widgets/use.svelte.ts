// Small reactive helpers for widgets. They wrap SDK stores so a widget reads `.value` and Svelte tracks it.
import { get, LOADING, type Readable, type TopicState, type WidgetContext } from '@rustydeck/sdk';

/** Follows any store for the life of the component. */
export function useStore<T>(store: Readable<T>): { readonly value: T } {
  let value = $state.raw<T>(get(store));
  $effect(() => store.subscribe((v) => (value = v)));
  return {
    get value() {
      return value;
    }
  };
}

/**
 * Follows a topic. The topic id may change (it comes from options); a changed id swaps the subscription.
 * `null` or `undefined` means "no topic yet" and gives the loading state.
 */
export function useTopic<T>(// any: widgets pass their own option type, and the topic helper does not read options.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  ctx: WidgetContext<any>, id: () => string | null | undefined,
  every?: number
): { readonly state: TopicState<T> } {
  let state = $state.raw<TopicState<T>>(LOADING as TopicState<T>);
  $effect(() => {
    const topic = id();
    if (!topic) {
      state = LOADING as TopicState<T>;
      return;
    }
    return ctx.topic<T>(topic, every).subscribe((v) => (state = v));
  });
  return {
    get state() {
      return state;
    }
  };
}