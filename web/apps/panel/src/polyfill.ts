// Svelte 5's runtime calls String.prototype.replaceAll, which Chromium 80 lacks (added in 85).
// Imported first in main.ts. Found by the syntax gate; see BLUEPRINT.md decision log.
if (!(String.prototype as { replaceAll?: unknown }).replaceAll) {
  Object.defineProperty(String.prototype, 'replaceAll', {
    configurable: true,
    writable: true,
    value(this: string, search: string | RegExp, replacement: string | ((...a: string[]) => string)): string {
      if (search instanceof RegExp) {
        if (!search.global) throw new TypeError('replaceAll must be called with a global RegExp');
        return this.replace(search, replacement as string);
      }
      return this.split(search).join(String(replacement));
    }
  });
}

