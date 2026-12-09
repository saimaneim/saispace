import { describe, expect, test } from "bun:test";
import { categorizeContextFiles } from "../components/ContextSections";
import type { ContextFile } from "../lib/types";

const at = (path: string): ContextFile => ({
  path,
  name: path.split("/").pop() ?? path,
  kind: "other",
  size: 1,
  modified_at: null,
});

describe("categorizeContextFiles", () => {
  test("keeps .agents/links in their own group", () => {
    const { links, config, others } = categorizeContextFiles([
      at(".agents/links/release-docs.toml"),
      at("docs/links/notes.md"),
      at(".agents/docs-map.toml"),
      at("AGENTS.md"),
    ]);

    expect(links.map((file) => file.name)).toEqual(["release-docs.toml"]);
    expect(config.map((file) => file.name)).toEqual(["docs-map.toml"]);
    expect(others.map((file) => file.name)).toContain("notes.md");
  });
});
