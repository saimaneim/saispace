import type { KeyboardEvent } from "react";

/**
 * Horizontal roving focus for a `role="tablist"` (WAI-ARIA tabs pattern):
 * arrows move between tabs and Home/End jump to the ends, wrapping around.
 * Returns the id that should be selected next, or `null` for other keys.
 */
export function tabForKey<T extends string>(
  event: KeyboardEvent<HTMLElement>,
  ids: readonly T[],
  current: T,
): T | null {
  const index = ids.indexOf(current);
  if (index < 0) return null;
  switch (event.key) {
    case "ArrowRight":
      return ids[(index + 1) % ids.length];
    case "ArrowLeft":
      return ids[(index - 1 + ids.length) % ids.length];
    case "Home":
      return ids[0];
    case "End":
      return ids[ids.length - 1];
    default:
      return null;
  }
}
