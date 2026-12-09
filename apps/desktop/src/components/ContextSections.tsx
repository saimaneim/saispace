import { ChevronRight, Link2, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { t } from "../lib/i18n";
import type { ContextFile } from "../lib/types";
import { cn } from "../lib/utils";

export function linkHint(file: ContextFile): string {
  if (!file.link) return "";
  return file.link.via === "symlink"
    ? t("Symlink to {target}", { target: file.link.target })
    : t("Imports {target}", { target: file.link.target });
}

export function LinkPill({ target, className }: { target: string; className?: string }) {
  return (
    <span
      className={cn(
        "bg-obsidian text-ash inline-flex h-5 max-w-[9rem] flex-shrink-0 items-center gap-1 rounded-md px-1.5 text-[11px]",
        className,
      )}
    >
      <Link2 className="h-2.5 w-2.5 flex-shrink-0" />
      <span className="truncate">{target}</span>
    </span>
  );
}

export function FileLabel({ file, label }: { file: ContextFile; label?: string }) {
  const name = label ?? file.name;
  if (!file.link) return <span className="flex-1 truncate">{name}</span>;
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2" title={linkHint(file)}>
      <span className="text-fog truncate">{name}</span>
      <LinkPill target={file.link.target} className="ml-auto" />
    </span>
  );
}

export function FileIcon({ file, icon: Icon }: { file: ContextFile; icon: LucideIcon }) {
  return <Icon className={cn("h-3.5 w-3.5 flex-shrink-0", file.link ? "text-ash" : "text-fog")} />;
}

export function CategorySection({
  icon: Icon,
  label,
  count,
  open,
  onToggle,
  children,
}: {
  icon: LucideIcon;
  label: string;
  count: number;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  return (
    <div className="pt-1">
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        className="text-fog hover:text-paper hover:bg-obsidian focus-visible:ring-accent/40 flex h-7 w-full items-center gap-1.5 rounded-md px-1.5 text-xs font-semibold transition-colors duration-[120ms] focus:outline-none focus-visible:ring-2"
      >
        <ChevronRight
          className={cn(
            "text-ash h-3.5 w-3.5 flex-shrink-0 transition-transform duration-[120ms]",
            open && "text-paper rotate-90",
          )}
        />
        <Icon className="text-fog h-3.5 w-3.5 flex-shrink-0" />
        <span className="flex-1 truncate text-left">{label}</span>
        <span className="text-ash text-[11px] font-normal tabular-nums">{count}</span>
      </button>
      {open && children}
    </div>
  );
}

export interface SkillSubgroup {
  id: string;
  name: string;
  baseDir: string;
  files: { file: ContextFile; relPath: string }[];
}

export interface CategorizedContext {
  guidelines: ContextFile[];
  skills: SkillSubgroup[];
  rules: ContextFile[];
  checks: ContextFile[];
  links: ContextFile[];
  config: ContextFile[];
  others: ContextFile[];
}

export function categorizeContextFiles(files: ContextFile[]): CategorizedContext {
  const guidelines: ContextFile[] = [];
  const rules: ContextFile[] = [];
  const checks: ContextFile[] = [];
  const links: ContextFile[] = [];
  const config: ContextFile[] = [];
  const others: ContextFile[] = [];
  const skillsMap = new Map<string, SkillSubgroup>();

  for (const file of files) {
    const normalized = file.path.replace(/\\/g, "/");
    const parts = normalized.split("/");

    if (parts.length === 1) {
      guidelines.push(file);
      continue;
    }

    const skillsIndex = parts.indexOf("skills");
    if (skillsIndex !== -1 && skillsIndex < parts.length - 1) {
      const skillName = parts[skillsIndex + 1];
      const baseDir = parts.slice(0, skillsIndex + 2).join("/");
      const relPath = parts.slice(skillsIndex + 2).join("/") || file.name;

      let subgroup = skillsMap.get(baseDir);
      if (!subgroup) {
        subgroup = {
          id: baseDir,
          name: skillName,
          baseDir,
          files: [],
        };
        skillsMap.set(baseDir, subgroup);
      }
      subgroup.files.push({ file, relPath });
      continue;
    }

    if (parts.includes("rules")) {
      rules.push(file);
      continue;
    }

    if (parts.includes("checks")) {
      checks.push(file);
      continue;
    }

    // Only `.agents/links` are link definitions; a project folder called
    // `links` elsewhere is ordinary context.
    let linksIndex = -1;
    for (let i = 0; i < parts.length - 1; i += 1) {
      if (parts[i] === ".agents" && parts[i + 1] === "links") linksIndex = i;
    }
    if (linksIndex !== -1) {
      links.push(file);
      continue;
    }

    // saispace's own configuration (.agents/docs-map.toml, skills-lock.json…)
    // is not context the agent reads, so it gets its own group.
    if (parts.includes(".agents") && parts.length > 1) {
      config.push(file);
      continue;
    }

    others.push(file);
  }

  const priorityRoot = ["AGENTS.md", "CLAUDE.md", "DESIGN.md", "README.md"];
  guidelines.sort((a, b) => {
    const ai = priorityRoot.indexOf(a.name);
    const bi = priorityRoot.indexOf(b.name);
    if (ai !== -1 && bi !== -1) return ai - bi;
    if (ai !== -1) return -1;
    if (bi !== -1) return 1;
    return a.name.localeCompare(b.name);
  });

  const skills = [...skillsMap.values()].sort((a, b) => a.name.localeCompare(b.name));
  for (const skill of skills) {
    skill.files.sort((a, b) => {
      if (a.relPath === "SKILL.md") return -1;
      if (b.relPath === "SKILL.md") return 1;
      return a.relPath.localeCompare(b.relPath);
    });
  }

  rules.sort((a, b) => a.name.localeCompare(b.name));
  checks.sort((a, b) => a.path.localeCompare(b.path));
  links.sort((a, b) => a.path.localeCompare(b.path));
  others.sort((a, b) => a.path.localeCompare(b.path));

  return { guidelines, skills, rules, checks, links, config, others };
}
