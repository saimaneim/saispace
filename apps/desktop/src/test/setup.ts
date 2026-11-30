import { afterEach, expect } from "bun:test";
import { clearMocks } from "@tauri-apps/api/mocks";
import type { TestingLibraryMatchers } from "@testing-library/jest-dom/matchers";
import * as matchers from "@testing-library/jest-dom/matchers";
import { cleanup } from "@testing-library/react";
import { applyLang } from "../lib/i18n";

type DomMatchers<T> = Omit<TestingLibraryMatchers<void, T>, "toBeEmpty">;

declare module "bun:test" {
  // eslint-disable-next-line @typescript-eslint/no-empty-object-type -- module augmentation needs an interface
  interface Matchers<T = unknown> extends DomMatchers<T> {}
}

expect.extend(matchers);

// The e2e suites drive the app by its Spanish labels: running them in Spanish
// also proves the Spanish dictionary covers every screen. i18n.test.ts covers
// English.
applyLang("es");

if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = () => {};
}
if (!Element.prototype.hasPointerCapture) {
  Element.prototype.hasPointerCapture = () => false;
}
if (!Element.prototype.releasePointerCapture) {
  Element.prototype.releasePointerCapture = () => {};
}

afterEach(async () => {
  cleanup();
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearMocks();
  delete (globalThis as { isTauri?: boolean }).isTauri;
  localStorage.clear();
});
