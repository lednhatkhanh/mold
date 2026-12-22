import { realpathSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export type SkillLocation = {
  readonly origin: string;
  readonly path: string;
};

export type SkillEntry = {
  readonly name: string;
  readonly locations: readonly SkillLocation[];
};

export type ProjectSkillEntry = {
  readonly name: string;
  readonly path: string;
};

export type ProjectOverlap = {
  readonly name: string;
  readonly projectPath: string;
  readonly globalLocations: readonly SkillLocation[];
};

export type SkillScanReport = {
  readonly globalSkillCount: number;
  readonly globalSkills: readonly SkillEntry[];
  readonly globalDuplicates: readonly SkillEntry[];
  readonly projectSkills: readonly ProjectSkillEntry[];
  readonly projectOverlapsGlobal: readonly ProjectOverlap[];
};

type SkillSource = {
  readonly origin: string;
  readonly dir: string;
};

type SkillsJsonConfig = {
  readonly entries?: readonly { readonly path?: string }[];
};

async function listSkillDirs(dir: string): Promise<string[]> {
  try {
    const entries = await readdir(dir, { withFileTypes: true });
    return entries
      .filter((entry) => entry.isDirectory() || entry.isSymbolicLink())
      .map((entry) => entry.name)
      .sort();
  } catch {
    return [];
  }
}

async function listDeclaredProjectSkillDirs(projectRoot: string): Promise<string[]> {
  const dirs = [join(projectRoot, ".agents", "skills")];
  try {
    const raw = await readFile(join(projectRoot, ".agents", "skills.json"), "utf8");
    const parsed = JSON.parse(raw) as SkillsJsonConfig;
    for (const entry of parsed.entries ?? []) {
      if (typeof entry.path === "string" && entry.path.length > 0 && !entry.path.startsWith("~")) {
        dirs.push(resolve(projectRoot, entry.path));
      }
    }
  } catch {
    // No .agents/skills.json present.
  }
  return [...new Set(dirs)];
}

export async function scanSkills(
  options: { readonly projectPath?: string | undefined; readonly includeSelf?: boolean | undefined } = {},
): Promise<SkillScanReport> {
  const home = homedir();
  const sources: SkillSource[] = [
    { origin: "gemini-config-skills", dir: join(home, ".gemini", "config", "skills") },
    { origin: "agents-skills", dir: join(home, ".agents", "skills") },
  ];

  const pluginsDir = join(home, ".gemini", "config", "plugins");
  try {
    const plugins = await readdir(pluginsDir, { withFileTypes: true });
    for (const plugin of plugins) {
      if (!plugin.isDirectory() && !plugin.isSymbolicLink()) continue;
      // Exclude Mold's own skills by default so linking Mold globally never causes self-drift.
      if (!options.includeSelf && plugin.name === "mold") continue;
      sources.push({
        origin: `plugin:${plugin.name}`,
        dir: join(pluginsDir, plugin.name, "skills"),
      });
    }
  } catch {
    // Plugins directory missing or unreadable.
  }

  const globalMap = new Map<string, SkillLocation[]>();
  for (const source of sources) {
    const names = await listSkillDirs(source.dir);
    for (const name of names) {
      const existing = globalMap.get(name) ?? [];
      existing.push({ origin: source.origin, path: join(source.dir, name) });
      globalMap.set(name, existing);
    }
  }

  const globalSkills: SkillEntry[] = [...globalMap.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, locations]) => ({ name, locations }));

  const globalDuplicates = globalSkills.filter((skill) => skill.locations.length > 1);

  const projectSkills: ProjectSkillEntry[] = [];
  let projectOverlapsGlobal: ProjectOverlap[] = [];
  if (options.projectPath) {
    const absProject = resolve(options.projectPath);
    const projectDirs = await listDeclaredProjectSkillDirs(absProject);
    const seen = new Set<string>();
    for (const dir of projectDirs) {
      const names = await listSkillDirs(dir);
      for (const name of names) {
        if (seen.has(name)) continue;
        seen.add(name);
        projectSkills.push({ name, path: join(dir, name) });
      }
    }
    projectSkills.sort((a, b) => a.name.localeCompare(b.name));
    projectOverlapsGlobal = projectSkills.flatMap((skill) => {
      const globalLocations = globalMap.get(skill.name);
      if (!globalLocations) return [];
      return [{ name: skill.name, projectPath: skill.path, globalLocations }];
    });
  }

  return {
    globalSkillCount: globalSkills.length,
    globalSkills,
    globalDuplicates,
    projectSkills,
    projectOverlapsGlobal,
  };
}

type ParsedArgs = {
  readonly projectPath: string | undefined;
  readonly json: boolean;
  readonly includeSelf: boolean;
};

function parseArgs(argv: readonly string[]): ParsedArgs {
  let projectPath: string | undefined;
  let json = false;
  let includeSelf = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--json") {
      json = true;
    } else if (arg === "--include-self") {
      includeSelf = true;
    } else if (arg === "--project") {
      const next = argv[i + 1];
      if (next) {
        projectPath = next;
        i += 1;
      }
    }
  }
  return { projectPath, json, includeSelf };
}

function formatMarkdown(report: SkillScanReport): string {
  const lines: string[] = [];
  lines.push("# Global & Project Skills Audit");
  lines.push("");
  lines.push(`- **Global skills discovered:** ${report.globalSkillCount}`);
  lines.push(`- **Global duplicates:** ${report.globalDuplicates.length}`);
  if (report.projectSkills.length > 0 || report.projectOverlapsGlobal.length > 0) {
    lines.push(`- **Project skills:** ${report.projectSkills.length}`);
    lines.push(`- **Project skills overlapping global:** ${report.projectOverlapsGlobal.length}`);
  }
  lines.push("");

  if (report.globalDuplicates.length > 0) {
    lines.push("## Duplicate Global Skills");
    for (const dup of report.globalDuplicates) {
      const locs = dup.locations.map((loc) => `\`${loc.path}\``).join(", ");
      lines.push(`- **${dup.name}**: ${locs}`);
    }
    lines.push("");
  }

  if (report.projectOverlapsGlobal.length > 0) {
    lines.push("## Project Skills Already Installed Globally (Remove from Project)");
    for (const overlap of report.projectOverlapsGlobal) {
      const locs = overlap.globalLocations.map((loc) => `\`${loc.origin}\``).join(", ");
      lines.push(`- **${overlap.name}** (project: \`${overlap.projectPath}\`, global: ${locs})`);
    }
    lines.push("");
  }

  lines.push("## Installed Global Skills");
  for (const skill of report.globalSkills) {
    const origins = skill.locations.map((loc) => loc.origin).join(", ");
    lines.push(`- \`${skill.name}\` (${origins})`);
  }

  return lines.join("\n");
}

function isMainModule(metaUrl: string): boolean {
  const entry = process.argv[1];
  if (!entry) return false;
  try {
    return realpathSync(fileURLToPath(metaUrl)) === realpathSync(resolve(entry));
  } catch {
    return fileURLToPath(metaUrl) === resolve(entry);
  }
}

const isDirectRun = isMainModule(import.meta.url);

if (isDirectRun) {
  const { projectPath, json, includeSelf } = parseArgs(process.argv.slice(2));
  const report = await scanSkills({ projectPath, includeSelf });
  if (json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    console.log(formatMarkdown(report));
  }
}
