#!/usr/bin/env bun
// Keeps documentation in step with the code that it describes.
//
//   bun scripts/docs-sync.ts [--base <ref>] [--task] [--annotate] [--strict]
//
// Reads .agents/docs-map.toml. For each coupling whose `when` files changed
// without any `update` file changing, it reports the gap. `--task` also leaves
// a task in `sai plan` (and closes it once the docs were touched), `--annotate`
// prints GitHub Actions warnings and `--strict` exits 1 on any gap. A `Docs: ok`
// line in a commit message of the range acknowledges the change.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

interface Couple {
  name: string;
  when: string[];
  update: string[];
}

const args = process.argv.slice(2);
const flag = (name: string) => args.includes(name);
const option = (name: string) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};

function git(...params: string[]): string {
  const result = spawnSync("git", params, { encoding: "utf8" });
  return result.status === 0 ? result.stdout.trim() : "";
}

/** Like `git`, but a failure stops the script: a bad ref must not look like "no changes". */
function gitOrDie(...params: string[]): string {
  const result = spawnSync("git", params, { encoding: "utf8" });
  if (result.status !== 0) {
    console.error(`docs-sync: git ${params.join(" ")} failed: ${result.stderr.trim()}`);
    process.exit(2);
  }
  return result.stdout.trim();
}

const base =
  option("--base") ||
  git("merge-base", "HEAD", "origin/main") ||
  git("merge-base", "HEAD", "main");
if (!base) {
  console.log("docs-sync: no base to compare against, skipping");
  process.exit(0);
}

const changed = gitOrDie("diff", "--name-only", `${base}..HEAD`).split("\n").filter(Boolean);
const messages = gitOrDie("log", "--format=%B", `${base}..HEAD`);
// Tasks are per branch: a push from another branch must not close this one's reminder.
const branch = git("branch", "--show-current");
const acknowledged = /^Docs:\s*ok\s*$/im.test(messages);

const map = Bun.TOML.parse(readFileSync(".agents/docs-map.toml", "utf8")) as { couple: Couple[] };
const matches = (patterns: string[], file: string) =>
  patterns.some((pattern) => new Bun.Glob(pattern).match(file));

interface Gap {
  title: string;
  couple: Couple;
  touched: string[];
}
const gaps: Gap[] = [];
const satisfied: string[] = [];
for (const couple of map.couple) {
  const touched = changed.filter((file) => matches(couple.when, file));
  // `sai plan task` accepts 200 characters: a long branch name is cut, not the task.
  const shortBranch = branch.length > 60 ? `${branch.slice(0, 59)}…` : branch;
  const title = `Docs: review ${couple.update.join(", ")} after changes to ${couple.name}${shortBranch ? ` [${shortBranch}]` : ""}`;
  if (touched.length === 0 || acknowledged || changed.some((file) => matches(couple.update, file))) {
    satisfied.push(title);
  } else {
    gaps.push({ title, couple, touched });
  }
}

for (const gap of gaps) {
  const sample = gap.touched.slice(0, 3).join(", ");
  const text = `${gap.couple.name}: ${gap.touched.length} file(s) changed (${sample}) but ${gap.couple.update.join(", ")} did not. Update the docs, or add "Docs: ok" to a commit message.`;
  console.log(`docs-sync: ${text}`);
  if (flag("--annotate")) console.log(`::warning title=Docs may be stale::${text}`);
}
if (gaps.length === 0) console.log("docs-sync: docs are in step with the code");

if (flag("--task") && !process.env.CI) {
  const sai = existsSync("target/debug/sai") ? "target/debug/sai" : "sai";
  // `sai plan` fails in a project that is not registered yet: no open tasks then,
  // and creating the first one registers it.
  const plan = spawnSync(sai, ["plan"], { encoding: "utf8" });
  const planText = plan.status === 0 ? plan.stdout : "";
  const open = (title: string) => {
    const openStatus = /\[(todo|in progress|blocked)\]/;
    const line = planText.split("\n").find((l) => openStatus.test(l) && l.includes(title));
    return line?.trim().split(/\s+/)[1];
  };
  for (const gap of gaps) {
    if (!open(gap.title)) {
      const added = spawnSync(sai, ["plan", "task", gap.title], { encoding: "utf8" });
      console.log(
        added.status === 0
          ? `docs-sync: task added: ${gap.title}`
          : `docs-sync: could not add the task (${added.stderr.trim()})`,
      );
    }
  }
  for (const title of satisfied) {
    const id = open(title);
    if (id) {
      spawnSync(sai, ["plan", "done", id], { encoding: "utf8" });
      console.log(`docs-sync: task closed: ${title}`);
    }
  }
}

process.exit(flag("--strict") && gaps.length > 0 ? 1 : 0);
