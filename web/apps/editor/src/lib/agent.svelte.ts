import { ApiClient } from './api';
import { createMockAgent } from './mock';
import { bootstrapSession } from './session';
import type { SessionInfo } from './api';

export type AgentStatus = 'loading' | 'ready' | 'unauthorized' | 'unavailable';

/** Reactive state for the connection to the agent. One instance serves the whole editor. */
class AgentState {
  status = $state<AgentStatus>('loading');
  session = $state<SessionInfo | null>(null);
  reason = $state('');
  api = $state(new ApiClient((input, init) => fetch(input, init)));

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
    this.api = new ApiClient(createMockAgent().fetch);
    await this.boot();
  }

  /** Drops the demo agent and tries the real one again. */
  async reconnect(): Promise<void> {
    this.session = null;
    this.api = new ApiClient((input, init) => fetch(input, init));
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
  }
}

export const agent = new AgentState();

