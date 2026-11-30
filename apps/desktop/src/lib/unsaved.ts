/**
 * Screens with edits that are not saved yet. Anything that would throw the
 * page away (a language change reloads the window) asks first.
 */
const dirty = new Set<string>();

export function setUnsaved(id: string, unsaved: boolean): void {
  if (unsaved) dirty.add(id);
  else dirty.delete(id);
}

export function hasUnsaved(): boolean {
  return dirty.size > 0;
}
