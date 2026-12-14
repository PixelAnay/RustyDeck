import { ApiClient } from './api';
import { createMockAgent } from './mock';
import { HubClient, openAgentSocket } from './hub';
import { readOnboarded } from './onboarding';
import { bootstrapSession } from './session';
import type { SessionInfo } from './api';

export type AgentStatus = 'loading' | 'ready' | 'unauthorized' | 'unavailable';

/** Reactive state for the connection to the agent. One instance serves the whole editor. */
class AgentState {
  status = $state<AgentStatus>('loading');
  session = $state<SessionInfo | null>(null);
  reason = $state('');
  api = $state(new ApiClient((input, init) => fetch(input, init)));
  /** Live topics from the agent (for example devices.usb). Replaced together with the api client in demo mode. */
  hub = $state.raw(new HubClient(() => openAgentSocket()));
  /** The agent's onboarded setting. Null while unknown, so an unreadable setting never forces the flow. */
  onboarded = $state<boolean | null>(null);

  get demo(): boolean {
    return this.session?.demo === true;
  }

  async boot(): Promise<void> {
    if (this.session === null) this.status = 'loading';
    const result = await bootstrapSession({
      api: this.api,
      hash: window.location.hash,
      clearFragment: () => {
        const clean = window.location.pathname + window.location.search;
        window.history.replaceState(null, '', clean);
      }
    });
    this.apply(result);
  }

  /** Switches to the in-memory demo agent. Only reachable through an explicit button. */
  async useDemo(): Promise<void> {
    this.session = null;
    const mock = createMockAgent();
    this.api = new ApiClient(mock.fetch);
    this.hub = new HubClient(mock.openSocket);
    await this.boot();
  }

  /** Drops the demo agent and tries the real one again. */
  async reconnect(): Promise<void> {
    this.session = null;
    this.api = new ApiClient((input, init) => fetch(input, init));
    this.hub = new HubClient(() => openAgentSocket());
    await this.boot();
  }

  private apply(result: Awaited<ReturnType<typeof bootstrapSession>>): void {
    if (result.status === 'ready') {
      this.session = result.session;
      this.reason = '';
    } else {
      this.session = null;
      this.reason = result.status === 'unavailable' ? result.reason : '';
    }
    this.status = result.status;
    if (result.status === 'ready') void this.loadOnboarded();
    else this.onboarded = null;
  }

  private async loadOnboarded(): Promise<void> {
    const api = this.api;
    try {
      const done = await readOnboarded(api);
      if (api === this.api) this.onboarded = done;
    } catch {
      // Settings that cannot be read leave the flag unknown. The editor opens as usual.
      if (api === this.api) this.onboarded = null;
    }
  }

  /** Called by the setup flow once it wrote the flag. */
  markOnboarded(): void {
    this.onboarded = true;
  }
}

export const agent = new AgentState();

