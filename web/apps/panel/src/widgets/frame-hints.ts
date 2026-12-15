// What a widget frame says when the PC gives no data. Every state names the cause and the next step (DESIGN.md section 10).
import { isSetupReason } from '@rustydeck/sdk';

const NEEDS_WINDOWS = new Set(['audio-mixer', 'microphone', 'on-air', 'pc-apps', 'power']);

/** The i18n key of the hint for a topic that never published, by widget type. */
export function waitingHint(type: string): string {
  if (type === 'weather' || type === 'forecast') return 'frame.hint.weather';
  if (type === 'value') return 'frame.hint.value';
  if (type === 'ai-claude-code' || type === 'ai-codex') return 'frame.hint.plugin';
  return 'frame.hint.generic';
}

export interface ReasonText {
  key: string;
  /** Plain text from the plugin, shown as is (never as HTML). */
  raw?: string;
}

/** Text for an unavailable or needs-setup topic. `reason` is the code or the text the agent or a plugin sent. */
export function reasonMessage(type: string, reason: string | null): ReasonText {
  if (reason === 'needs_setup' && (type === 'weather' || type === 'forecast')) return { key: 'frame.noWeather' };
  if (reason === 'not_configured') return { key: 'frame.notConfigured' };
  if (reason === 'invalid_config') return { key: 'frame.invalidConfig' };
  if (reason === 'not_supported') {
    if (type === 'gpu') return { key: 'frame.needsNvidia' };
    if (NEEDS_WINDOWS.has(type)) return { key: 'frame.needsWindows' };
    return { key: 'frame.notSupported' };
  }
  if (reason === 'permission') return { key: 'frame.permission' };
  // A plugin explains itself in a sentence ("Claude Code data was not found on this computer").
  if (reason && !isSetupReason(reason) && !/^[a-z_]{3,20}$/.test(reason)) return { key: 'frame.unavailable', raw: reason };
  return { key: 'frame.unavailable' };
}