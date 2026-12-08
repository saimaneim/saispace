import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import { WindowControls } from "../components/WindowControls";

describe("WindowControls", () => {
  test("renders nothing outside Tauri", () => {
    // `bun run dev` serves the app in a plain browser; reading Tauri internals
    // during render would take the whole header down.
    const { container } = render(<WindowControls />);
    expect(container.innerHTML).toBe("");
  });
});
