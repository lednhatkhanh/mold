import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { scanSkills } from "./check-global-skills.ts";

type PackageSource = {
  readonly name: string;
  readonly distTags: readonly string[];
  readonly pinnedUnstable: boolean;
  readonly checkPnpmSkills: boolean;
  readonly notes: string;
};

type DocKind = "markdown" | "text" | "html";

type DocSource = {
  readonly id: string;
  readonly url: string;
  readonly kind: DocKind;
};

type SourcesFile = {
  readonly nodeLtsUrl: string;
  readonly packages: readonly PackageSource[];
  readonly docs: readonly DocSource[];
};

type NodeLtsRelease = {
  readonly version: string;
  readonly lts: string | false;
  readonly date: string;
};

type NodeLtsSnapshot = {
  readonly url: string;
  readonly version?: string;
  readonly major?: number;
  readonly codename?: string;
  readonly date?: string;
  readonly error?: string;
};

type PackageSnapshot = {
  readonly name: string;
  readonly pinnedUnstable?: boolean;
  readonly versions?: Record<string, string>;
  readonly hasSkillsHint?: boolean | null;
  readonly error?: string;
};

type DocSnapshot = {
  readonly id: string;
  readonly url: string;
  readonly status?: number;
  readonly lastUpdated?: string | null;
  readonly hash?: string;
  readonly error?: string;
};

type Snapshot = {
  readonly generatedAt: string;
  readonly nodeLts: NodeLtsSnapshot;
  readonly packages: Record<string, PackageSnapshot>;
  readonly docs: Record<string, DocSnapshot>;
  readonly globalSkills: {
    readonly names: readonly string[];
    readonly duplicates: readonly string[];
  };
};

type DiffChanges = {
  readonly nodeLts: Array<{ readonly from: string | null; readonly to: string; readonly codename: string }>;
  readonly packages: Array<
    | { readonly name: string; readonly kind: "removed" }
    | { readonly name: string; readonly kind: "added"; readonly versions: Record<string, string> }
    | {
        readonly name: string;
        readonly kind: "updated";
        readonly pinnedUnstable: boolean;
        readonly from: Record<string, string>;
        readonly to: Record<string, string>;
        readonly hasSkillsHint?: { readonly from: boolean | null; readonly to: boolean | null };
      }
  >;
  readonly docs: Array<
    | { readonly id: string; readonly kind: "removed" }
    | { readonly id: string; readonly url: string; readonly kind: "added"; readonly lastUpdated: string | null }
    | {
        readonly id: string;
        readonly url: string;
        readonly kind: "changed";
        readonly lastUpdated: { readonly from: string | null; readonly to: string | null };
        readonly hash: { readonly from: string | null; readonly to: string | null };
      }
  >;
  readonly globalSkills: Array<{ readonly added: readonly string[]; readonly removed: readonly string[] }>;
  readonly errors: string[];
};

type DriftReport = {
  readonly hasDrift: boolean;
  readonly baselineGeneratedAt: string | null;
  readonly checkedAt: string;
  readonly changes: DiffChanges;
};

type NpmRegistryData = {
  readonly "dist-tags"?: Record<string, string>;
  readonly versions?: Record<string, { readonly skills?: unknown; readonly files?: readonly unknown[] }>;
};

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = dirname(__dirname);
const sourcesPath = join(repoRoot, "sources.json");
const baselinePath = join(repoRoot, "baseline.json");

const REQUEST_TIMEOUT_MS = 12_000;
const CONCURRENCY = 6;

function parseArgs(argv: readonly string[]): { readonly writeBaseline: boolean; readonly json: boolean } {
  return {
    writeBaseline: argv.includes("--write-baseline"),
    json: argv.includes("--json"),
  };
}

async function fetchWithTimeout(url: string, headers: Record<string, string> = {}): Promise<Response> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
  try {
    return await fetch(url, {
      headers: { "User-Agent": "mold-upstream-checker/1.0", ...headers },
      signal: controller.signal,
    });
  } finally {
    clearTimeout(timer);
  }
}

async function runPool<T, R>(items: readonly T[], worker: (item: T) => Promise<R>): Promise<R[]> {
  const results = new Array<R>(items.length);
  let nextIndex = 0;

  async function runOne(): Promise<void> {
    while (nextIndex < items.length) {
      const idx = nextIndex;
      nextIndex += 1;
      const item = items[idx];
      if (item !== undefined) {
        results[idx] = await worker(item);
      }
    }
  }

  const workers = Array.from({ length: Math.min(CONCURRENCY, items.length) }, () => runOne());
  await Promise.all(workers);
  return results;
}

function normalizeDocContent(text: string, kind: DocKind): string {
  if (kind === "html") {
    const mainMatch = /<main[^>]*>([\s\S]*?)<\/main>/i.exec(text);
    const body = mainMatch?.[1] ?? text;
    return body
      .replace(/<script[\s\S]*?<\/script>/gi, " ")
      .replace(/<style[\s\S]*?<\/style>/gi, " ")
      .replace(/<[^>]+>/g, " ")
      .replace(/\s+/g, " ")
      .trim();
  }
  return text
    .replace(/\r\n/g, "\n")
    .replace(/^Generated at:.*$/gm, "")
    .trim();
}

function extractLastUpdated(text: string): string | null {
  const match = /^lastUpdated:\s*["']?([^"'\n]+)["']?/m.exec(text);
  return match?.[1] ? match[1].trim() : null;
}

function sha256(content: string): string {
  return createHash("sha256").update(content).digest("hex").slice(0, 16);
}

async function checkNodeLts(url: string): Promise<NodeLtsSnapshot> {
  try {
    const res = await fetchWithTimeout(url);
    if (!res.ok) return { url, error: `HTTP ${res.status}` };
    const releases = (await res.json()) as NodeLtsRelease[];
    const lts = releases.find((entry) => typeof entry.lts === "string" && entry.lts.length > 0);
    if (!lts || typeof lts.lts !== "string") {
      return { url, error: "No active LTS release found" };
    }
    const majorPart = lts.version.replace(/^v/, "").split(".")[0] ?? "0";
    return {
      url,
      version: lts.version,
      major: Number.parseInt(majorPart, 10),
      codename: lts.lts,
      date: lts.date,
    };
  } catch (err) {
    return { url, error: err instanceof Error ? err.message : String(err) };
  }
}

async function checkPackage(pkg: PackageSource): Promise<PackageSnapshot> {
  const encoded = encodeURIComponent(pkg.name);
  const url = `https://registry.npmjs.org/${encoded}`;
  try {
    const res = await fetchWithTimeout(url, {
      Accept: "application/vnd.npm.install-v1+json",
    });
    if (!res.ok) {
      return { name: pkg.name, error: `HTTP ${res.status}` };
    }
    const data = (await res.json()) as NpmRegistryData;
    const distTags = data["dist-tags"] ?? {};
    const versions: Record<string, string> = {};
    for (const tag of pkg.distTags) {
      const value = distTags[tag];
      if (value) versions[tag] = value;
    }

    if (pkg.checkPnpmSkills) {
      const targetTag = versions["rc"] ?? versions["latest"];
      const versionMeta = targetTag ? data.versions?.[targetTag] : undefined;
      const hasSkillsHint = versionMeta
        ? Boolean(versionMeta.skills) ||
          (Array.isArray(versionMeta.files) && versionMeta.files.some((f) => String(f).includes("skill")))
        : null;
      return { name: pkg.name, pinnedUnstable: pkg.pinnedUnstable, versions, hasSkillsHint };
    }

    return { name: pkg.name, pinnedUnstable: pkg.pinnedUnstable, versions };
  } catch (err) {
    return { name: pkg.name, error: err instanceof Error ? err.message : String(err) };
  }
}

async function checkDoc(doc: DocSource): Promise<DocSnapshot> {
  try {
    const res = await fetchWithTimeout(doc.url);
    if (!res.ok) {
      return { id: doc.id, url: doc.url, status: res.status, error: `HTTP ${res.status}` };
    }
    const raw = await res.text();
    const lastUpdated = extractLastUpdated(raw);
    const normalized = normalizeDocContent(raw, doc.kind);
    return {
      id: doc.id,
      url: doc.url,
      status: res.status,
      lastUpdated,
      hash: sha256(normalized),
    };
  } catch (err) {
    return { id: doc.id, url: doc.url, error: err instanceof Error ? err.message : String(err) };
  }
}

async function buildSnapshot(sources: SourcesFile): Promise<Snapshot> {
  const [nodeLts, packageResults, docResults, skillsReport] = await Promise.all([
    checkNodeLts(sources.nodeLtsUrl),
    runPool(sources.packages, checkPackage),
    runPool(sources.docs, checkDoc),
    scanSkills(),
  ]);

  const packages: Record<string, PackageSnapshot> = {};
  for (const pkg of packageResults) packages[pkg.name] = pkg;

  const docs: Record<string, DocSnapshot> = {};
  for (const doc of docResults) docs[doc.id] = doc;

  return {
    generatedAt: new Date().toISOString(),
    nodeLts,
    packages,
    docs,
    globalSkills: {
      names: skillsReport.globalSkills.map((s) => s.name),
      duplicates: skillsReport.globalDuplicates.map((s) => s.name),
    },
  };
}

function diffSnapshots(baseline: Snapshot, live: Snapshot): DriftReport {
  const changes: DiffChanges = {
    nodeLts: [],
    packages: [],
    docs: [],
    globalSkills: [],
    errors: [],
  };

  if (live.nodeLts.error) {
    changes.errors.push(`Node LTS (${live.nodeLts.url}): ${live.nodeLts.error}`);
  } else if (live.nodeLts.version && baseline.nodeLts.version !== live.nodeLts.version) {
    changes.nodeLts.push({
      from: baseline.nodeLts.version ?? null,
      to: live.nodeLts.version,
      codename: live.nodeLts.codename ?? "unknown",
    });
  }

  const allPkgNames = new Set([...Object.keys(baseline.packages), ...Object.keys(live.packages)]);
  for (const name of [...allPkgNames].sort()) {
    const prev = baseline.packages[name];
    const curr = live.packages[name];
    if (!curr) {
      changes.packages.push({ name, kind: "removed" });
      continue;
    }
    if (curr.error) {
      changes.errors.push(`Package ${name}: ${curr.error}`);
      continue;
    }
    if (!prev) {
      changes.packages.push({ name, kind: "added", versions: curr.versions ?? {} });
      continue;
    }
    const prevVer = JSON.stringify(prev.versions ?? {});
    const currVer = JSON.stringify(curr.versions ?? {});
    const skillChanged = prev.hasSkillsHint !== curr.hasSkillsHint && curr.hasSkillsHint !== undefined;
    if (prevVer !== currVer || skillChanged) {
      changes.packages.push({
        name,
        kind: "updated",
        pinnedUnstable: Boolean(curr.pinnedUnstable),
        from: prev.versions ?? {},
        to: curr.versions ?? {},
        ...(skillChanged
          ? { hasSkillsHint: { from: prev.hasSkillsHint ?? null, to: curr.hasSkillsHint ?? null } }
          : {}),
      });
    }
  }

  const allDocIds = new Set([...Object.keys(baseline.docs), ...Object.keys(live.docs)]);
  for (const id of [...allDocIds].sort()) {
    const prev = baseline.docs[id];
    const curr = live.docs[id];
    if (!curr) {
      changes.docs.push({ id, kind: "removed" });
      continue;
    }
    if (curr.error) {
      changes.errors.push(`Doc ${id} (${curr.url}): ${curr.error}`);
      continue;
    }
    if (!prev) {
      changes.docs.push({ id, url: curr.url, kind: "added", lastUpdated: curr.lastUpdated ?? null });
      continue;
    }
    if (prev.hash !== curr.hash || prev.lastUpdated !== curr.lastUpdated) {
      changes.docs.push({
        id,
        url: curr.url,
        kind: "changed",
        lastUpdated: { from: prev.lastUpdated ?? null, to: curr.lastUpdated ?? null },
        hash: { from: prev.hash ?? null, to: curr.hash ?? null },
      });
    }
  }

  const prevSkills = new Set(baseline.globalSkills.names);
  const currSkills = new Set(live.globalSkills.names);
  const addedSkills = [...currSkills].filter((s) => !prevSkills.has(s)).sort();
  const removedSkills = [...prevSkills].filter((s) => !currSkills.has(s)).sort();
  if (addedSkills.length > 0 || removedSkills.length > 0) {
    changes.globalSkills.push({ added: addedSkills, removed: removedSkills });
  }

  const hasDrift =
    changes.nodeLts.length > 0 ||
    changes.packages.length > 0 ||
    changes.docs.length > 0 ||
    changes.globalSkills.length > 0 ||
    changes.errors.length > 0;

  return { hasDrift, baselineGeneratedAt: baseline.generatedAt, checkedAt: live.generatedAt, changes };
}

function formatDiffMarkdown(diff: DriftReport): string {
  if (!diff.hasDrift) {
    return `No upstream drift detected (baseline: ${diff.baselineGeneratedAt ?? "unknown"}, checked: ${diff.checkedAt}).`;
  }

  const lines: string[] = [];
  lines.push("# Mold Upstream Drift Report");
  lines.push("");
  lines.push(`- **Baseline:** ${diff.baselineGeneratedAt ?? "none"}`);
  lines.push(`- **Checked:** ${diff.checkedAt}`);
  lines.push("");

  if (diff.changes.nodeLts.length > 0) {
    lines.push("## Node LTS & Toolchain");
    for (const item of diff.changes.nodeLts) {
      lines.push(`- Node.js LTS: \`${item.from ?? "none"}\` → \`${item.to}\` (${item.codename})`);
    }
    lines.push("");
  }

  if (diff.changes.packages.length > 0) {
    lines.push("## Package Version Changes");
    for (const item of diff.changes.packages) {
      if (item.kind === "updated") {
        const tag = item.pinnedUnstable ? " [pinned unstable]" : "";
        lines.push(`- **${item.name}**${tag}: \`${JSON.stringify(item.from)}\` → \`${JSON.stringify(item.to)}\``);
        if (item.hasSkillsHint) {
          lines.push(`  - pnpm skills hint changed: \`${item.hasSkillsHint.from}\` → \`${item.hasSkillsHint.to}\``);
        }
      } else {
        lines.push(`- **${item.name}**: ${item.kind}`);
      }
    }
    lines.push("");
  }

  if (diff.changes.docs.length > 0) {
    lines.push("## Documentation & AI Guide Changes");
    for (const item of diff.changes.docs) {
      if (item.kind === "changed") {
        const updated =
          item.lastUpdated.from !== item.lastUpdated.to
            ? ` (lastUpdated: \`${item.lastUpdated.from}\` → \`${item.lastUpdated.to}\`)`
            : "";
        lines.push(`- **${item.id}**${updated}: ${item.url}`);
      } else {
        lines.push(`- **${item.id}**: ${item.kind}`);
      }
    }
    lines.push("");
  }

  if (diff.changes.globalSkills.length > 0) {
    lines.push("## Global Skill Drift");
    for (const item of diff.changes.globalSkills) {
      if (item.added.length > 0) lines.push(`- Added globally: ${item.added.map((s) => `\`${s}\``).join(", ")}`);
      if (item.removed.length > 0) lines.push(`- Removed globally: ${item.removed.map((s) => `\`${s}\``).join(", ")}`);
    }
    lines.push("");
  }

  if (diff.changes.errors.length > 0) {
    lines.push("## Fetch Errors / Broken URLs");
    for (const err of diff.changes.errors) {
      lines.push(`- ${err}`);
    }
    lines.push("");
  }

  return lines.join("\n");
}

const args = parseArgs(process.argv.slice(2));
const sources = JSON.parse(await readFile(sourcesPath, "utf8")) as SourcesFile;
const live = await buildSnapshot(sources);

if (args.writeBaseline) {
  await writeFile(baselinePath, `${JSON.stringify(live, null, 2)}\n`, "utf8");
  const pkgErrors = Object.values(live.packages).filter((p) => p.error).length;
  const docErrors = Object.values(live.docs).filter((d) => d.error).length;
  console.log(
    `Wrote baseline.json (Node LTS: ${live.nodeLts.version ?? live.nodeLts.error}, packages: ${Object.keys(live.packages).length} [${pkgErrors} errors], docs: ${Object.keys(live.docs).length} [${docErrors} errors], global skills: ${live.globalSkills.names.length}).`,
  );
  process.exit(0);
}

let baseline: Snapshot;
try {
  baseline = JSON.parse(await readFile(baselinePath, "utf8")) as Snapshot;
} catch {
  console.error("No baseline.json found. Run with --write-baseline first.");
  process.exit(1);
}

const diff = diffSnapshots(baseline, live);
if (args.json) {
  console.log(JSON.stringify(diff, null, 2));
} else {
  console.log(formatDiffMarkdown(diff));
}
