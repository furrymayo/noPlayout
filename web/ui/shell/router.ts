// Hash routes (ADR 0131 / ADR-E): `#/playout` (default), `#/setup`, `#/settings/<section>`,
// `#/health` (`?window=1` for the second Tauri window). No router dependency: four routes.

export const SETTINGS_SECTIONS = [
  'general',
  'outputs',
  'hotkeys',
  'remote',
  'storage',
  'diagnostics',
  'about',
] as const;

export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export type Route =
  | { screen: 'playout' }
  | { screen: 'edit' }
  | { screen: 'datasources' }
  | { screen: 'setup' }
  | { screen: 'settings'; section: SettingsSection }
  | { screen: 'health'; window: boolean };

export const DEFAULT_ROUTE: Route = { screen: 'playout' };

/** `location.hash` → route; anything unknown is Playout. */
export function parseHash(hash: string): Route {
  const raw = hash.replace(/^#/, '');
  const [path, query = ''] = raw.split('?');
  const parts = (path ?? '').split('/').filter(Boolean);
  const params = new URLSearchParams(query);
  switch (parts[0]) {
    case 'edit':
      return { screen: 'edit' };
    case 'datasources':
      return { screen: 'datasources' };
    case 'setup':
      return { screen: 'setup' };
    case 'settings': {
      const section = parts[1] as SettingsSection | undefined;
      return {
        screen: 'settings',
        section: section && (SETTINGS_SECTIONS as readonly string[]).includes(section) ? section : 'general',
      };
    }
    case 'health':
      return { screen: 'health', window: params.get('window') === '1' };
    default:
      return DEFAULT_ROUTE;
  }
}

/** The `href` for a route (`#/settings/outputs`). */
export function hrefFor(route: Route): string {
  switch (route.screen) {
    case 'edit':
      return '#/edit';
    case 'datasources':
      return '#/datasources';
    case 'playout':
      return '#/playout';
    case 'setup':
      return '#/setup';
    case 'settings':
      return `#/settings/${route.section}`;
    case 'health':
      return route.window ? '#/health?window=1' : '#/health';
  }
}

export function navigate(route: Route): void {
  location.hash = hrefFor(route);
}

export function sameRoute(a: Route, b: Route): boolean {
  return hrefFor(a) === hrefFor(b);
}
