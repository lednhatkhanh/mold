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

type SkillRepoSource = {
  readonly id: string;
  readonly installCmd: string;
  readonly githubRepo?: string;
  readonly notes: string;
};

type CrateSource = {
  readonly name: string;
  readonly watchFeaturePattern?: string;
  readonly notes: string;
};

type TerraformProviderSource = {
  readonly id: string;
  readonly url: string;
};

type TerraformSource = {
  readonly checkpointUrl: string;
  readonly providers: readonly TerraformProviderSource[];
};

type SourcesFile = {
  readonly nodeLtsUrl: string;
  readonly rustChannelUrl?: string;
  readonly terraform?: TerraformSource;
  readonly packages: readonly PackageSource[];
  readonly crates?: readonly CrateSource[];
  readonly docs: readonly DocSource[];
  readonly skillRepos?: readonly SkillRepoSource[];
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

type QuarantinedRelease = {
  readonly version: string;
  readonly publishedAt: string;
};

type PackageSnapshot = {
  readonly name: string;
  readonly pinnedUnstable?: boolean;
  readonly versions?: Record<string, string>;
  readonly quarantined?: Record<string, QuarantinedRelease>;
  readonly pnpmSkills?: readonly string[];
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

type SkillRepoSnapshot = {
  readonly id: string;
  readonly githubRepo: string;
  readonly headSha?: string;
  readonly committedAt?: string;
  readonly error?: string;
};

type RustStableSnapshot = {
  readonly url: string;
  readonly version?: string;
  readonly edition?: string;
  readonly date?: string;
  readonly error?: string;
};

type CrateSnapshot = {
  readonly name: string;
  readonly version?: string;
  readonly watchedFeatures?: readonly string[];
  readonly error?: string;
};

type TerraformSnapshot = {
  readonly version?: string;
  readonly providers?: Record<string, string>;
  readonly error?: string;
};

type PortableBaseline = {
  readonly generatedAt: string;
  readonly nodeLts: NodeLtsSnapshot;
  readonly rustStable?: RustStableSnapshot;
  readonly terraform?: TerraformSnapshot;
  readonly packages: Record<string, PackageSnapshot>;
  readonly crates?: Record<string, CrateSnapshot>;
  readonly docs: Record<string, DocSnapshot>;
  readonly skillRepos: Record<string, SkillRepoSnapshot>;
};

type LocalSkillsState = {
  readonly generatedAt: string;
  readonly names: readonly string[];
  readonly duplicates: readonly string[];
};

type DiffChanges = {
  readonly nodeLts: Array<{ readonly from: string | null; readonly to: string; readonly codename: string }>;
  readonly rustStable: Array<{ readonly from: string | null; readonly to: string }>;
  readonly terraform: Array<{ readonly target: string; readonly from: string | null; readonly to: string }>;
  readonly packages: Array<
    | { readonly name: string; readonly kind: "removed" }
    | { readonly name: string; readonly kind: "added"; readonly versions: Record<string, string> }
    | {
        readonly name: string;
        readonly kind: "updated";
        readonly pinnedUnstable: boolean;
        readonly from: Record<string, string>;
        readonly to: Record<string, string>;
        readonly pnpmSkills?: { readonly from: readonly string[]; readonly to: readonly string[] };
      }
  >;
  readonly crates: Array<
    | { readonly name: string; readonly kind: "removed" }
    | { readonly name: string; readonly kind: "added"; readonly version: string }
    | {
        readonly name: string;
        readonly kind: "updated";
        readonly from: string | null;
        readonly to: string;
        readonly watchedFeatures?: { readonly from: readonly string[]; readonly to: readonly string[] };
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
  readonly skillRepos: Array<
    | { readonly id: string; readonly kind: "removed" }
    | { readonly id: string; readonly githubRepo: string; readonly kind: "added"; readonly headSha: string | null }
    | {
        readonly id: string;
        readonly githubRepo: string;
        readonly kind: "updated";
        readonly fromSha: string | null;
        readonly toSha: string;
        readonly committedAt: string | null;
      }
  >;
  readonly globalSkills: Array<{ readonly added: readonly string[]; readonly removed: readonly string[] }>;
  readonly quarantined: Array<{
    readonly name: string;
    readonly tag: string;
    readonly version: string;
    readonly publishedAt: string;
    readonly resolvedVersion: string | null;
  }>;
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
  readonly time?: Record<string, string>;
};

type JsDelivrFlatResponse = {
  readonly files?: readonly { readonly name?: string }[];
};

type GitHubCommitEntry = {
  readonly sha?: string;
  readonly commit?: {
    readonly committer?: {
      readonly date?: string;
    };
  };
};

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = dirname(__dirname);
const sourcesPath = join(repoRoot, "sources.json");
const baselinePath = join(repoRoot, "baseline.json");
const localStatePath = join(repoRoot, ".mold-local.json");

const REQUEST_TIMEOUT_MS = 20_000;
const CONCURRENCY = 6;
const MIN_RELEASE_AGE_MINUTES = 1440;
const MIN_RELEASE_AGE_MS = MIN_RELEASE_AGE_MINUTES * 60_000;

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
      headers: { "User-Agent": "mold-upstream-checker/1.3", ...headers },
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

async function detectPnpmNativeSkills(pkgName: string, version: string): Promise<string[]> {
  try {
    const url = `https://data.jsdelivr.com/v1/packages/npm/${pkgName}@${encodeURIComponent(version)}?structure=flat`;
    const res = await fetchWithTimeout(url);
    if (!res.ok) return [];
    const data = (await res.json()) as JsDelivrFlatResponse;
    const found = new Set<string>();
    for (const file of data.files ?? []) {
      const match = /^\/skills\/([^/]+)\/SKILL\.md$/i.exec(file.name ?? "");
      if (match?.[1]) {
        found.add(match[1]);
      }
    }
    return [...found].sort();
  } catch {
    return [];
  }
}

type ParsedSemver = {
  readonly major: number;
  readonly minor: number;
  readonly patch: number;
  readonly prerelease: string | undefined;
};

function parseSemver(version: string): ParsedSemver | null {
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-(.+))?$/.exec(version);
  if (!match?.[1] || !match[2] || !match[3]) return null;
  return {
    major: Number.parseInt(match[1], 10),
    minor: Number.parseInt(match[2], 10),
    patch: Number.parseInt(match[3], 10),
    prerelease: match[4],
  };
}

function comparePrerelease(a: string | undefined, b: string | undefined): number {
  if (a === b) return 0;
  if (a === undefined) return 1;
  if (b === undefined) return -1;
  const aParts = a.split(".");
  const bParts = b.split(".");
  const len = Math.max(aParts.length, bParts.length);
  for (let i = 0; i < len; i += 1) {
    const ap = aParts[i];
    const bp = bParts[i];
    if (ap === undefined) return -1;
    if (bp === undefined) return 1;
    const aNum = /^\d+$/.test(ap) ? Number.parseInt(ap, 10) : null;
    const bNum = /^\d+$/.test(bp) ? Number.parseInt(bp, 10) : null;
    if (aNum !== null && bNum !== null) {
      if (aNum !== bNum) return aNum - bNum;
    } else if (aNum !== null) {
      return -1;
    } else if (bNum !== null) {
      return 1;
    } else if (ap !== bp) {
      return ap < bp ? -1 : 1;
    }
  }
  return 0;
}

function compareSemver(a: ParsedSemver, b: ParsedSemver): number {
  if (a.major !== b.major) return a.major - b.major;
  if (a.minor !== b.minor) return a.minor - b.minor;
  if (a.patch !== b.patch) return a.patch - b.patch;
  return comparePrerelease(a.prerelease, b.prerelease);
}

function isMatureRelease(publishedAt: string | undefined, nowMs: number): boolean {
  if (!publishedAt) return true;
  const publishedMs = Date.parse(publishedAt);
  if (Number.isNaN(publishedMs)) return true;
  return nowMs - publishedMs >= MIN_RELEASE_AGE_MS;
}

function findNewestMatureVersion(
  time: Record<string, string>,
  tag: string,
  targetVersion: string,
  nowMs: number,
): string | null {
  const targetParsed = parseSemver(targetVersion);
  const candidates: Array<{ readonly version: string; readonly parsed: ParsedSemver }> = [];

  for (const [ver, ts] of Object.entries(time)) {
    if (ver === "created" || ver === "modified") continue;
    if (!isMatureRelease(ts, nowMs)) continue;
    const parsed = parseSemver(ver);
    if (!parsed) continue;

    if (tag === "latest" && targetParsed?.prerelease === undefined) {
      if (parsed.prerelease !== undefined) continue;
    } else if (tag !== "latest") {
      if (!parsed.prerelease) continue;
      if (parsed.prerelease !== tag && !parsed.prerelease.startsWith(`${tag}.`) && !parsed.prerelease.startsWith(`${tag}-`)) {
        continue;
      }
    }

    if (targetParsed && compareSemver(parsed, targetParsed) > 0) continue;
    candidates.push({ version: ver, parsed });
  }

  candidates.sort((a, b) => compareSemver(b.parsed, a.parsed));
  return candidates[0]?.version ?? null;
}

async function checkPackage(
  pkg: PackageSource,
  existingBaseline: PackageSnapshot | undefined,
  nowMs: number,
): Promise<PackageSnapshot> {
  const encoded = encodeURIComponent(pkg.name);
  const url = `https://registry.npmjs.org/${encoded}`;
  try {
    const res = await fetchWithTimeout(url, {
      Accept: "application/json",
    });
    if (!res.ok) {
      return { name: pkg.name, error: `HTTP ${res.status}` };
    }
    const data = (await res.json()) as NpmRegistryData;
    const distTags = data["dist-tags"] ?? {};
    const time = data.time ?? {};
    const versions: Record<string, string> = {};
    const quarantined: Record<string, QuarantinedRelease> = {};

    for (const tag of pkg.distTags) {
      const distVersion = distTags[tag];
      if (!distVersion) continue;
      const publishedAt = time[distVersion];
      if (isMatureRelease(publishedAt, nowMs)) {
        versions[tag] = distVersion;
      } else {
        quarantined[tag] = { version: distVersion, publishedAt: publishedAt ?? new Date(nowMs).toISOString() };
        const mature =
          findNewestMatureVersion(time, tag, distVersion, nowMs) ?? existingBaseline?.versions?.[tag];
        if (mature) {
          versions[tag] = mature;
        }
      }
    }

    const quarantinedField = Object.keys(quarantined).length > 0 ? { quarantined } : {};

    if (pkg.checkPnpmSkills) {
      const targetVersion = versions["rc"] ?? versions["latest"];
      const pnpmSkills = targetVersion ? await detectPnpmNativeSkills(pkg.name, targetVersion) : [];
      return { name: pkg.name, pinnedUnstable: pkg.pinnedUnstable, versions, ...quarantinedField, pnpmSkills };
    }

    return { name: pkg.name, pinnedUnstable: pkg.pinnedUnstable, versions, ...quarantinedField };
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

async function checkSkillRepo(repo: SkillRepoSource): Promise<SkillRepoSnapshot | null> {
  if (!repo.githubRepo) return null;
  const headers: Record<string, string> = {
    Accept: "application/vnd.github+json",
  };
  const token = process.env["GITHUB_TOKEN"];
  if (token) {
    headers["Authorization"] = `Bearer ${token}`;
  }
  try {
    const res = await fetchWithTimeout(
      `https://api.github.com/repos/${repo.githubRepo}/commits?per_page=1`,
      headers,
    );
    if (!res.ok) {
      return { id: repo.id, githubRepo: repo.githubRepo, error: `HTTP ${res.status}` };
    }
    const commits = (await res.json()) as GitHubCommitEntry[];
    const latest = commits[0];
    if (!latest?.sha) {
      return { id: repo.id, githubRepo: repo.githubRepo, error: "No commits returned" };
    }
    return {
      id: repo.id,
      githubRepo: repo.githubRepo,
      headSha: latest.sha.slice(0, 12),
      ...(latest.commit?.committer?.date ? { committedAt: latest.commit.committer.date } : {}),
    };
  } catch (err) {
    return {
      id: repo.id,
      githubRepo: repo.githubRepo,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

async function checkRustStable(url: string): Promise<RustStableSnapshot> {
  try {
    const res = await fetchWithTimeout(url);
    if (!res.ok) return { url, error: `HTTP ${res.status}` };
    const text = await res.text();
    const versionMatch = text.match(/\[pkg\.rust\]\s+version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)/);
    const dateMatch = text.match(/^date\s*=\s*"([^"]+)"/m);
    if (!versionMatch?.[1]) return { url, error: "Could not parse Rust stable version" };
    return {
      url,
      version: versionMatch[1],
      edition: "2024",
      ...(dateMatch?.[1] ? { date: dateMatch[1] } : {}),
    };
  } catch (err) {
    return { url, error: err instanceof Error ? err.message : String(err) };
  }
}

type CratesIoResponse = {
  readonly crate?: {
    readonly max_stable_version?: string;
    readonly max_version?: string;
  };
  readonly versions?: readonly {
    readonly num?: string;
    readonly yanked?: boolean;
    readonly created_at?: string;
    readonly features?: Record<string, readonly string[]>;
  }[];
};

async function checkCrate(crate: CrateSource, nowMs: number): Promise<CrateSnapshot> {
  try {
    const res = await fetchWithTimeout(`https://crates.io/api/v1/crates/${encodeURIComponent(crate.name)}`, {
      Accept: "application/json",
    });
    if (!res.ok) return { name: crate.name, error: `HTTP ${res.status}` };
    const data = (await res.json()) as CratesIoResponse;
    const versions = (data.versions ?? []).filter((v) => !v.yanked && typeof v.num === "string" && !v.num.includes("-"));
    const mature = versions.find((v) => {
      if (!v.created_at) return true;
      const ms = Date.parse(v.created_at);
      return Number.isNaN(ms) || nowMs - ms >= MIN_RELEASE_AGE_MS;
    });
    const chosen = mature ?? versions[0];
    const version = chosen?.num ?? data.crate?.max_stable_version ?? data.crate?.max_version;
    if (!version) return { name: crate.name, error: "No stable version found" };

    let watchedFeatures: string[] | undefined;
    if (crate.watchFeaturePattern && chosen?.features) {
      const re = new RegExp(crate.watchFeaturePattern);
      watchedFeatures = Object.keys(chosen.features)
        .filter((f) => re.test(f))
        .sort();
    }

    return {
      name: crate.name,
      version,
      ...(watchedFeatures ? { watchedFeatures } : {}),
    };
  } catch (err) {
    return { name: crate.name, error: err instanceof Error ? err.message : String(err) };
  }
}

async function checkTerraform(tf: TerraformSource): Promise<TerraformSnapshot> {
  try {
    const cliRes = await fetchWithTimeout(tf.checkpointUrl, { Accept: "application/json" });
    if (!cliRes.ok) return { error: `Terraform checkpoint HTTP ${cliRes.status}` };
    const cliData = (await cliRes.json()) as { readonly current_version?: string };
    const providers: Record<string, string> = {};
    for (const provider of tf.providers) {
      const pRes = await fetchWithTimeout(provider.url, { Accept: "application/json" });
      if (!pRes.ok) return { error: `Provider ${provider.id} HTTP ${pRes.status}` };
      const pData = (await pRes.json()) as { readonly version?: string };
      if (pData.version) providers[provider.id] = pData.version;
    }
    return {
      ...(cliData.current_version ? { version: cliData.current_version } : {}),
      providers,
    };
  } catch (err) {
    return { error: err instanceof Error ? err.message : String(err) };
  }
}

async function buildSnapshots(
  sources: SourcesFile,
  existingBaseline: PortableBaseline | null,
): Promise<{
  readonly baseline: PortableBaseline;
  readonly localSkills: LocalSkillsState;
}> {
  const nowMs = Date.now();
  const githubRepos = (sources.skillRepos ?? []).filter((r) => Boolean(r.githubRepo));
  const [nodeLts, rustStable, terraform, packageResults, crateResults, docResults, repoResults, skillsReport] =
    await Promise.all([
      checkNodeLts(sources.nodeLtsUrl),
      sources.rustChannelUrl ? checkRustStable(sources.rustChannelUrl) : Promise.resolve(undefined),
      sources.terraform ? checkTerraform(sources.terraform) : Promise.resolve(undefined),
      runPool(sources.packages, (pkg) => checkPackage(pkg, existingBaseline?.packages[pkg.name], nowMs)),
      runPool(sources.crates ?? [], (crate) => checkCrate(crate, nowMs)),
      runPool(sources.docs, checkDoc),
      runPool(githubRepos, checkSkillRepo),
      scanSkills(),
    ]);

  const packages: Record<string, PackageSnapshot> = {};
  for (const pkg of packageResults) packages[pkg.name] = pkg;

  const crates: Record<string, CrateSnapshot> = {};
  for (const crate of crateResults) crates[crate.name] = crate;

  const docs: Record<string, DocSnapshot> = {};
  for (const doc of docResults) docs[doc.id] = doc;

  const skillRepos: Record<string, SkillRepoSnapshot> = {};
  for (const repo of repoResults) {
    if (repo) skillRepos[repo.id] = repo;
  }

  const now = new Date().toISOString();
  return {
    baseline: {
      generatedAt: now,
      nodeLts,
      ...(rustStable ? { rustStable } : {}),
      ...(terraform ? { terraform } : {}),
      packages,
      ...(Object.keys(crates).length > 0 ? { crates } : {}),
      docs,
      skillRepos,
    },
    localSkills: {
      generatedAt: now,
      names: skillsReport.globalSkills.map((s) => s.name),
      duplicates: skillsReport.globalDuplicates.map((s) => s.name),
    },
  };
}

function diffSnapshots(
  baseline: PortableBaseline,
  live: PortableBaseline,
  prevLocalSkills: LocalSkillsState | null,
  liveLocalSkills: LocalSkillsState,
): DriftReport {
  const changes: DiffChanges = {
    nodeLts: [],
    rustStable: [],
    terraform: [],
    packages: [],
    crates: [],
    docs: [],
    skillRepos: [],
    globalSkills: [],
    quarantined: [],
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

  if (live.rustStable?.error) {
    changes.errors.push(`Rust stable (${live.rustStable.url}): ${live.rustStable.error}`);
  } else if (live.rustStable?.version && baseline.rustStable?.version !== live.rustStable.version) {
    changes.rustStable.push({
      from: baseline.rustStable?.version ?? null,
      to: live.rustStable.version,
    });
  }

  if (live.terraform?.error) {
    changes.errors.push(`Terraform: ${live.terraform.error}`);
  } else if (live.terraform) {
    if (live.terraform.version && baseline.terraform?.version !== live.terraform.version) {
      changes.terraform.push({
        target: "terraform",
        from: baseline.terraform?.version ?? null,
        to: live.terraform.version,
      });
    }
    const prevProviders = baseline.terraform?.providers ?? {};
    for (const [id, ver] of Object.entries(live.terraform.providers ?? {})) {
      if (prevProviders[id] !== ver) {
        changes.terraform.push({ target: id, from: prevProviders[id] ?? null, to: ver });
      }
    }
  }

  const prevCrates = baseline.crates ?? {};
  const liveCrates = live.crates ?? {};
  const allCrateNames = new Set([...Object.keys(prevCrates), ...Object.keys(liveCrates)]);
  for (const name of [...allCrateNames].sort()) {
    const prev = prevCrates[name];
    const curr = liveCrates[name];
    if (!curr) {
      changes.crates.push({ name, kind: "removed" });
      continue;
    }
    if (curr.error) {
      changes.errors.push(`Crate ${name}: ${curr.error}`);
      continue;
    }
    if (!prev && curr.version) {
      changes.crates.push({ name, kind: "added", version: curr.version });
      continue;
    }
    const prevFeat = prev?.watchedFeatures ?? [];
    const currFeat = curr.watchedFeatures ?? [];
    const featChanged = JSON.stringify(prevFeat) !== JSON.stringify(currFeat);
    if (curr.version && (prev?.version !== curr.version || featChanged)) {
      changes.crates.push({
        name,
        kind: "updated",
        from: prev?.version ?? null,
        to: curr.version,
        ...(featChanged ? { watchedFeatures: { from: prevFeat, to: currFeat } } : {}),
      });
    }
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
    if (curr.quarantined) {
      for (const [tag, q] of Object.entries(curr.quarantined)) {
        changes.quarantined.push({
          name,
          tag,
          version: q.version,
          publishedAt: q.publishedAt,
          resolvedVersion: curr.versions?.[tag] ?? null,
        });
      }
    }
    if (!prev) {
      changes.packages.push({ name, kind: "added", versions: curr.versions ?? {} });
      continue;
    }
    const prevVer = JSON.stringify(prev.versions ?? {});
    const currVer = JSON.stringify(curr.versions ?? {});
    const prevSkills = prev.pnpmSkills ?? [];
    const currSkills = curr.pnpmSkills ?? [];
    const skillsChanged = JSON.stringify(prevSkills) !== JSON.stringify(currSkills);
    if (prevVer !== currVer || skillsChanged) {
      changes.packages.push({
        name,
        kind: "updated",
        pinnedUnstable: Boolean(curr.pinnedUnstable),
        from: prev.versions ?? {},
        to: curr.versions ?? {},
        ...(skillsChanged ? { pnpmSkills: { from: prevSkills, to: currSkills } } : {}),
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

  const prevRepos = baseline.skillRepos ?? {};
  const allRepoIds = new Set([...Object.keys(prevRepos), ...Object.keys(live.skillRepos)]);
  for (const id of [...allRepoIds].sort()) {
    const prev = prevRepos[id];
    const curr = live.skillRepos[id];
    if (!curr) {
      changes.skillRepos.push({ id, kind: "removed" });
      continue;
    }
    if (curr.error) {
      changes.errors.push(`Skill repo ${id} (${curr.githubRepo}): ${curr.error}`);
      continue;
    }
    if (!prev) {
      changes.skillRepos.push({
        id,
        githubRepo: curr.githubRepo,
        kind: "added",
        headSha: curr.headSha ?? null,
      });
      continue;
    }
    if (curr.headSha && prev.headSha !== curr.headSha) {
      changes.skillRepos.push({
        id,
        githubRepo: curr.githubRepo,
        kind: "updated",
        fromSha: prev.headSha ?? null,
        toSha: curr.headSha,
        committedAt: curr.committedAt ?? null,
      });
    }
  }

  if (prevLocalSkills) {
    const prevSkills = new Set(prevLocalSkills.names);
    const currSkills = new Set(liveLocalSkills.names);
    const addedSkills = [...currSkills].filter((s) => !prevSkills.has(s)).sort();
    const removedSkills = [...prevSkills].filter((s) => !currSkills.has(s)).sort();
    if (addedSkills.length > 0 || removedSkills.length > 0) {
      changes.globalSkills.push({ added: addedSkills, removed: removedSkills });
    }
  }

  const hasDrift =
    changes.nodeLts.length > 0 ||
    changes.rustStable.length > 0 ||
    changes.terraform.length > 0 ||
    changes.packages.length > 0 ||
    changes.crates.length > 0 ||
    changes.docs.length > 0 ||
    changes.skillRepos.length > 0 ||
    changes.globalSkills.length > 0 ||
    changes.errors.length > 0;

  return { hasDrift, baselineGeneratedAt: baseline.generatedAt, checkedAt: live.generatedAt, changes };
}

function formatDiffMarkdown(diff: DriftReport): string {
  const lines: string[] = [];
  if (!diff.hasDrift) {
    lines.push(`No upstream drift detected (baseline: ${diff.baselineGeneratedAt ?? "unknown"}, checked: ${diff.checkedAt}).`);
    if (diff.changes.quarantined.length > 0) {
      lines.push("");
      lines.push(`## Quarantined Releases (< ${MIN_RELEASE_AGE_MINUTES}m maturity — held back from baseline.json)`);
      for (const item of diff.changes.quarantined) {
        const resolved = item.resolvedVersion ? ` (using mature \`${item.resolvedVersion}\`)` : "";
        lines.push(`- **${item.name}** \`${item.tag}\`: \`${item.version}\` published ${item.publishedAt}${resolved}`);
      }
    }
    return lines.join("\n");
  }

  lines.push("# Mold Upstream Drift Report");
  lines.push("");
  lines.push(`- **Baseline:** ${diff.baselineGeneratedAt ?? "none"}`);
  lines.push(`- **Checked:** ${diff.checkedAt}`);
  lines.push("");

  if (diff.changes.nodeLts.length > 0 || diff.changes.rustStable.length > 0 || diff.changes.terraform.length > 0) {
    lines.push("## Runtime & Toolchain Releases");
    for (const item of diff.changes.nodeLts) {
      lines.push(`- Node.js LTS: \`${item.from ?? "none"}\` → \`${item.to}\` (${item.codename})`);
    }
    for (const item of diff.changes.rustStable) {
      lines.push(`- Rust stable: \`${item.from ?? "none"}\` → \`${item.to}\``);
    }
    for (const item of diff.changes.terraform) {
      lines.push(`- ${item.target}: \`${item.from ?? "none"}\` → \`${item.to}\``);
    }
    lines.push("");
  }

  if (diff.changes.crates.length > 0) {
    lines.push("## Rust Crate Changes (crates.io)");
    for (const item of diff.changes.crates) {
      if (item.kind === "updated") {
        lines.push(`- **${item.name}**: \`${item.from ?? "none"}\` → \`${item.to}\``);
        if (item.watchedFeatures) {
          lines.push(
            `  - watched features changed: \`${JSON.stringify(item.watchedFeatures.from)}\` → \`${JSON.stringify(item.watchedFeatures.to)}\``,
          );
        }
      } else {
        lines.push(`- **${item.name}**: ${item.kind}`);
      }
    }
    lines.push("");
  }

  if (diff.changes.packages.length > 0) {
    lines.push("## Package Version & Native Skills Changes");
    for (const item of diff.changes.packages) {
      if (item.kind === "updated") {
        const tag = item.pinnedUnstable ? " [pinned unstable]" : "";
        lines.push(`- **${item.name}**${tag}: \`${JSON.stringify(item.from)}\` → \`${JSON.stringify(item.to)}\``);
        if (item.pnpmSkills) {
          lines.push(
            `  - pnpm native skills changed: \`${JSON.stringify(item.pnpmSkills.from)}\` → \`${JSON.stringify(item.pnpmSkills.to)}\``,
          );
        }
      } else {
        lines.push(`- **${item.name}**: ${item.kind}`);
      }
    }
    lines.push("");
  }

  if (diff.changes.skillRepos.length > 0) {
    lines.push("## Official Skill Repository Changes");
    for (const item of diff.changes.skillRepos) {
      if (item.kind === "updated") {
        const dateSuffix = item.committedAt ? ` (${item.committedAt})` : "";
        lines.push(`- **${item.id}** (\`${item.githubRepo}\`): \`${item.fromSha ?? "none"}\` → \`${item.toSha}\`${dateSuffix}`);
      } else {
        lines.push(`- **${item.id}**: ${item.kind}`);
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
    lines.push("## Local Global Skill Drift");
    for (const item of diff.changes.globalSkills) {
      if (item.added.length > 0) lines.push(`- Added globally: ${item.added.map((s) => `\`${s}\``).join(", ")}`);
      if (item.removed.length > 0) lines.push(`- Removed globally: ${item.removed.map((s) => `\`${s}\``).join(", ")}`);
    }
    lines.push("");
  }

  if (diff.changes.quarantined.length > 0) {
    lines.push(`## Quarantined Releases (< ${MIN_RELEASE_AGE_MINUTES}m maturity — held back from baseline.json)`);
    for (const item of diff.changes.quarantined) {
      const resolved = item.resolvedVersion ? ` (using mature \`${item.resolvedVersion}\`)` : "";
      lines.push(`- **${item.name}** \`${item.tag}\`: \`${item.version}\` published ${item.publishedAt}${resolved}`);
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

function stripQuarantinedForBaseline(snapshot: PortableBaseline): PortableBaseline {
  const packages: Record<string, PackageSnapshot> = {};
  for (const [name, pkg] of Object.entries(snapshot.packages)) {
    const { quarantined: _quarantined, ...clean } = pkg;
    packages[name] = clean;
  }
  return { ...snapshot, packages };
}

const args = parseArgs(process.argv.slice(2));
const sources = JSON.parse(await readFile(sourcesPath, "utf8")) as SourcesFile;

let existingBaseline: PortableBaseline | null = null;
try {
  existingBaseline = JSON.parse(await readFile(baselinePath, "utf8")) as PortableBaseline;
} catch {
  // No existing baseline yet.
}

const { baseline: live, localSkills: liveLocalSkills } = await buildSnapshots(sources, existingBaseline);

if (args.writeBaseline) {
  const portable = stripQuarantinedForBaseline(live);
  await writeFile(baselinePath, `${JSON.stringify(portable, null, 2)}\n`, "utf8");
  await writeFile(localStatePath, `${JSON.stringify(liveLocalSkills, null, 2)}\n`, "utf8");
  const pkgErrors = Object.values(live.packages).filter((p) => p.error).length;
  const quarantinedCount = Object.values(live.packages).reduce(
    (sum, p) => sum + Object.keys(p.quarantined ?? {}).length,
    0,
  );
  const docErrors = Object.values(live.docs).filter((d) => d.error).length;
  const repoErrors = Object.values(live.skillRepos).filter((r) => r.error).length;
  const crateCount = Object.keys(live.crates ?? {}).length;
  const crateErrors = Object.values(live.crates ?? {}).filter((c) => c.error).length;
  console.log(
    `Wrote baseline.json + .mold-local.json (Node LTS: ${live.nodeLts.version ?? live.nodeLts.error}, Rust: ${live.rustStable?.version ?? "n/a"}, Terraform: ${live.terraform?.version ?? "n/a"}, packages: ${Object.keys(live.packages).length} [${pkgErrors} errors, ${quarantinedCount} quarantined <24h], crates: ${crateCount} [${crateErrors} errors], docs: ${Object.keys(live.docs).length} [${docErrors} errors], skillRepos: ${Object.keys(live.skillRepos).length} [${repoErrors} errors], local global skills: ${liveLocalSkills.names.length}).`,
  );
  process.exit(0);
}

if (!existingBaseline) {
  console.error("No baseline.json found. Run with --write-baseline first.");
  process.exit(1);
}
const baseline = existingBaseline;

let prevLocalSkills: LocalSkillsState | null = null;
try {
  prevLocalSkills = JSON.parse(await readFile(localStatePath, "utf8")) as LocalSkillsState;
} catch {
  // First run on this machine — seed local state silently on next refresh:baseline.
}

const diff = diffSnapshots(baseline, live, prevLocalSkills, liveLocalSkills);
if (args.json) {
  console.log(JSON.stringify(diff, null, 2));
} else {
  console.log(formatDiffMarkdown(diff));
}
