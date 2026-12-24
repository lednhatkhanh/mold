# Toolchain Reference

## Runtime & Package Manager

- **Node.js:** Always target the latest active Node.js LTS (do not freeze to one version forever). Write the active major to `.nvmrc` and `engines.node` (e.g. `">=26"`).
- **Module system:** ESM-only — every `package.json` must declare `"type": "module"`.
- **pnpm:** Latest pnpm 12+, recorded in `packageManager`.
  - Centralize shared dependency versions in `pnpm-workspace.yaml` under `catalog:`.
  - Keep supply-chain protections enabled: `minimumReleaseAge: 1440` and an explicit `allowBuilds:` allowlist.
  - Enable pnpm 12.11+ native dependency skills globally in `~/.config/pnpm/config.yaml` (`skills.dirs: [".agents/skills"]`) and approve per-project with `pnpm approve <pkg>` (never put non-empty `skills.dirs` in project `pnpm-workspace.yaml`).
  - Exact-pin all `0.x`, `beta`, and `rc` packages (`oxfmt`, `@shadcn/lint`, `cn`, `foxact`, `drizzle-orm`, `drizzle-kit`, `better-auth`).

## TypeScript

- Always use the latest TypeScript compatible with `oxlint-tsgolint`.
- Required flags:
  - `strict: true`
  - `noUncheckedIndexedAccess: true`
  - `exactOptionalPropertyTypes: true`
  - `verbatimModuleSyntax: true`
  - `erasableSyntaxOnly: true`
  - `noImplicitOverride: true`, `noImplicitReturns: true`, `noFallthroughCasesInSwitch: true`, `noPropertyAccessFromIndexSignature: true`, `useUnknownInCatchVariables: true`, `isolatedModules: true`, `noUncheckedSideEffectImports: true`, `allowUnreachableCode: false`
- Explicit `.ts`/`.tsx` relative extension imports:
  - Next.js apps (`noEmit: true`, Turbopack): `"allowImportingTsExtensions": true`.
  - Emitted workspace packages (if any): `"rewriteRelativeImportExtensions": true`.
- Path imports: use `package.json` `"imports": { "#/*": "./src/*" }`. Never use `baseUrl`.

## React Compiler & Cache Components

- Always enable `cacheComponents: true`, `partialPrefetching: true`, `reactCompiler: true`, and `experimental: { turbopackRustReactCompiler: true }` in `next.config.ts`.
- Also enable `logging: { browserToTerminal: true }` so browser console errors appear in the dev terminal.
- **Fallback:** If the Rust React Compiler hits a build bug, remove `experimental.turbopackRustReactCompiler`, install `babel-plugin-react-compiler` as a devDependency, and keep `reactCompiler: true`.

## Linter & Formatter (Oxc)

- **Linter:** `oxlint --type-aware --deny-warnings --format=agent` with `oxlint-tsgolint` and `@shadcn/lint` loaded via `jsPlugins`.
  - Enable `plugins`: `typescript`, `react`, `nextjs`, `jsx-a11y`, `unicorn`, `import`, `node`, `oxc` (plus `vitest` on `**/*.test.{ts,tsx}` with `vitest/no-disabled-tests`, `vitest/no-focused-tests`, `vitest/no-commented-out-tests`, `vitest/no-identical-title`, `vitest/no-import-node-test`, `vitest/consistent-vitest-vi`, `vitest/prefer-import-in-mock`, `vitest/prefer-spy-on`, and `vitest/no-duplicate-hooks`).
  - Set `categories: { correctness: "error" }`, `options: { typeAware: true, reportUnusedDisableDirectives: "error" }`, and `settings.shadcn.ui: "#/components/ui"`.
  - Enforce `unicorn/filename-case: ["error", { "case": "kebabCase" }]` and `unicorn/no-abusive-eslint-disable`.
  - Enforce `typescript/consistent-type-definitions: ["error", "type"]` (disabled for `**/*.d.ts`) and `typescript/explicit-module-boundary-types` on public boundaries (`**/src/domain/**/*.ts`, `**/src/lib/**/*.ts`, `**/src/features/*/queries.ts`, `**/src/features/*/actions.ts`).
  - Enforce `jsx-a11y`, `import/no-cycle`, `no-console`, `node/no-process-env` (off in `**/src/env/**/*.ts`, root `*.config.{ts,mjs,js}`, `scripts/**/*`, and `e2e/**/*.{ts,tsx}`), `no-script-url`, and `react/jsx-no-script-url`.
  - Keep `no-restricted-imports` strictly to **installed** packages (`next/router`, `next/head`, `foxact` / `foxact/*`) plus `**/src/domain/**/*.ts` purity (never bloat `.oxlintrc.json` with uninstalled libraries).
  - Ignore `.next/**`, `out/**`, `coverage/**`, `next-env.d.ts`, `.agents/skills/**`, and `**/packages/contracts/src/generated.ts` (in both `.oxlintrc.json` and `oxfmt.config.ts`).
  - Enforce zero escapes via Oxlint: `typescript/no-explicit-any` plus all 5 type-aware `typescript/no-unsafe-*` rules (`argument`, `assignment`, `call`, `member-access`, `return`), no `!`, no `@ts-ignore`, and no uncommented disables. Parse untrusted data (`JSON.parse`, `response.json()`) as `unknown` and narrow with Zod 4 or type guards.
- **Vitest:** Set `restoreMocks: true` in `vitest.config.ts` so spies/mocks never leak across tests.
- **Formatter:** `oxfmt` configured in `oxfmt.config.ts` (never CLI formatting flags).
  - Enable `sortImports`.
  - Enable `sortTailwindcss` with `stylesheet: "src/app/globals.css"` and `functions: ["cn"]`.
  - Do not run Prettier alongside `oxfmt`.

## Repo Hygiene

- **Lefthook:** Run format + lint on staged files (`pre-commit`), typecheck + changed unit tests (`pre-push`).
- **knip:** Run inside `pnpm verify` to catch unused files, exports, and dependencies.
