// Small i18n layer. English is the source language (AGENTS.md section 7).
// Other languages add a dictionary with the same keys and call setMessages().
const en = {
  'app.name': 'RustyDeck',
  'app.editor': 'Editor',
  'app.skip': 'Skip to content',
  'nav.label': 'Editor sections',
  'nav.layout': 'Layout',
  'nav.widgets': 'Widgets',
  'nav.devices': 'Devices',
  'nav.automation': 'Automation',
  'nav.plugins': 'Plugins',
  'nav.settings': 'Settings',
  'nav.diagnostics': 'Diagnostics',

  'agent.live': 'Agent connected',
  'agent.demo': 'Demo data',
  'agent.unavailable': 'Agent not reachable',
  'agent.unauthorized': 'Not signed in',
  'agent.checking': 'Checking agent',

  'boot.loading.title': 'Connecting to the RustyDeck agent',
  'boot.loading.body': 'Looking for the agent on this computer.',
  'boot.unavailable.title': 'The RustyDeck agent is not reachable',
  'boot.unavailable.body':
    'The editor could not reach the agent on this computer. Start RustyDeck from the Start menu or run the agent, then try again.',
  'boot.unavailable.detail': 'Last error: {reason}',
  'boot.unauthorized.title': 'This editor needs a fresh link',
  'boot.unauthorized.body':
    'The agent did not accept this session. Open the editor from the RustyDeck tray icon to get a link with a new key.',
  'boot.retry': 'Try again',
  'boot.demo': 'Preview with demo data',
  'demo.banner': 'Demo data. No agent is connected, so nothing here is saved to your computer.',
  'demo.exit': 'Leave demo and reconnect',

  'state.loading': 'Loading',
  'state.error': 'Could not load this section.',
  'state.retry': 'Try again',
  'state.notBuilt': 'Not built yet',

  'layout.title': 'Layout',
  'layout.lead': 'Pages and widgets for the selected layout profile.',
  'layout.file': 'Layout file',
  'layout.profile': 'Profile',
  'layout.revision': 'Revision',
  'layout.pages': 'Pages',
  'layout.loading': 'Loading the default layout file',
  'layout.empty.title': 'This layout has no pages yet',
  'layout.empty.body':
    'The page canvas is not built yet. Until it lands you can edit layouts/default.toml by hand, and changes apply within a second.',
  'layout.planned': 'Planned in this view',
  'layout.planned.canvas': 'Canvas with a live phone preview',
  'layout.planned.catalog': 'Widget search, focused with the / key',
  'layout.planned.inspector': 'Inspector for the selected widget',
  'layout.planned.undo': 'Undo and redo for every change',

  'widgets.title': 'Widgets',
  'widgets.lead': 'The catalog of widgets you can place on a page.',
  'widgets.empty.title': 'The catalog is empty',
  'widgets.empty.body':
    'Widget manifests are not loaded yet. Each entry will show what it needs before you place it, for example a connected service.',

  'devices.title': 'Devices',
  'devices.lead': 'Phones and browsers that show your panel.',
  'devices.empty.title': 'No devices listed yet',
  'devices.empty.body':
    'Pairing is not built yet. It will cover USB, Wi-Fi and any browser, with a checklist for each step.',
  'devices.planned.usb': 'USB: adb found, phone authorized, app installed, link up',
  'devices.planned.wifi': 'Wi-Fi: one switch and a pairing QR code',
  'devices.planned.browser': 'Browser panel: a code you enter on any device',

  'automation.title': 'Automation',
  'automation.lead': 'Actions the panel can run and rules that react to events.',
  'automation.empty.title': 'No actions or rules yet',
  'automation.empty.body':
    'The panel only sends action ids. You will define the shortcuts and macros here, on this computer.',
  'automation.planned.actions': 'Actions: shortcuts and macros',
  'automation.planned.rules': 'Rules: when something happens, do something',
  'automation.planned.push': 'Push values and notifications from other programs',

  'plugins.title': 'Plugins',
  'plugins.lead': 'Extra widgets and data sources that you install.',
  'plugins.empty.title': 'No plugins installed',
  'plugins.empty.body':
    'Plugin install is off by default. When it exists, every plugin shows a plain-language permission review before it runs.',

  'settings.title': 'Settings',
  'settings.lead': 'How the editor looks and behaves on this computer.',
  'settings.theme': 'Theme',
  'settings.theme.help': 'System follows your operating system and switches by itself.',
  'theme.system': 'System',
  'theme.paper': 'Paper',
  'theme.graphite': 'Graphite',
  'theme.black': 'Black',
  'settings.planned': 'Other settings (units, language, ports, updates) are not built yet.',

  'diagnostics.title': 'Diagnostics',
  'diagnostics.lead': 'What the editor knows about its connection to the agent.',
  'diagnostics.connection': 'Connection',
  'diagnostics.status': 'Status',
  'diagnostics.source': 'Data source',
  'diagnostics.source.live': 'Live agent',
  'diagnostics.source.demo': 'Demo data',
  'diagnostics.source.none': 'None',
  'diagnostics.version': 'Agent version',
  'diagnostics.unknown': 'No data',
  'diagnostics.recheck': 'Check again',
  'diagnostics.checking': 'Checking',

  'notfound.title': 'There is no page at this address',
  'notfound.body': 'The editor has no section called "{path}".',
  'notfound.back': 'Go to Layout',

  'api.unavailable': 'The agent did not answer.',
  'api.unauthorized': 'The agent rejected the session.',
  'api.conflict': 'Another change was saved first. Reload this section and try again.',
  'api.badResponse': 'The agent sent a response the editor cannot read.',
  'api.failed': 'The agent returned an error ({status}).'
} as const;

export type MessageKey = keyof typeof en;
type Messages = Record<MessageKey, string>;

let messages: Messages = en;

export function setMessages(next: Partial<Messages>): void {
  messages = { ...en, ...next };
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const template = messages[key];
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in params ? String(params[name]) : whole
  );
}
