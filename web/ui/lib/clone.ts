// Schema defaults are JSON from the manifest file and may be Svelte $state proxies,
// which structuredClone refuses.
export function copyJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value));
}
