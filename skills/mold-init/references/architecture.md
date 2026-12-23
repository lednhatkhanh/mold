# Architecture Reference

## Directory Layout (Mandatory `src/`)

Keep the repository root minimal.

### Single-app layout
```text
.
├─ AGENTS.md
├─ .agents/
│  ├─ hooks.json                 # Invokes native Rust `mold hook` (<2ms, zero Node dep)
│  └─ skills/                    # Project-only Antigravity skills (never duplicate global skills)
├─ pnpm-workspace.yaml
├─ .oxlintrc.json · oxfmt.config.ts · tsconfig.json · next.config.ts
├─ knip.json · lefthook.yml · vitest.config.ts · playwright.config.ts
├─ e2e/ · scripts/
└─ src/
   ├─ app/                       # Routes: thin, compose features
   ├─ features/<feature>/
   │  ├─ components/
   │  ├─ server/                 # Starts with import "server-only"
   │  ├─ schema.ts               # Shared Zod 4 schema
   │  ├─ actions.ts              # next-safe-action mutations
   │  ├─ queries.ts              # RSC read functions
   │  └─ *.test.ts
   ├─ domain/                    # Pure TS: no react, next, drizzle-orm, or server imports
   ├─ server/                    # Shared server modules (db, auth), each starts with import "server-only"
   ├─ components/ui/             # In-house React Aria + Tailwind + cn components
   ├─ components/ui/form/        # Pre-wired TanStack Form + React Aria fields
   ├─ env/{server,client}.ts     # Zod-direct env validation (only place process.env is allowed)
   └─ lib/{hooks/index,result,cn,safe-action,form}.ts
```

### Moon monorepo layout
- Root holds `.moon/{workspace,toolchains}.yml`, `.moon/tasks/*.yml`, `.prototools`, `.dockerignore` (with `.moon/cache`), `pnpm-workspace.yaml` (when JS/TS is active), `Cargo.toml` workspace (when Rust is active), shared configs, `AGENTS.md`, and `.agents/`.
- Apps live under `apps/web/src/...`, TS libraries under `packages/*/src/...`, Rust services under `services/*/src/...`, and optional GCP Terraform under `infra/gcp/`.
- Web app lives at `apps/web/src/...` (same internal structure as above).
- Shared packages live at `packages/<pkg>/src/...` with explicit `package.json` `exports` — never deep-import across packages.

## Naming & Coding Style

- **Files:** kebab-case (`file-name.ts`, `react-component.tsx`), enforced by `unicorn/filename-case`.
- **Functions over classes:** Prefer plain functions and ES modules over classes, **without** banning `class` in lint. Classes remain allowed where idiomatic (e.g., `Error` subclasses or class-based APIs).
- **Types over interfaces:** Default to `type` aliases for object shapes, props, DTOs, and domain models (closed, no accidental merging, compatible with `Record<string, unknown>`, consistent with `z.infer<>` and unions). Use `interface` only for module augmentation / global declaration merging (`*.d.ts`, `declare module`, `declare global`) or intentional extensible contracts / class `implements`.
- **No generic barrel files:** Do not create `index.ts` re-export dumps except curated facades like `src/lib/hooks/index.ts`.

## Boundaries & Security

- **Env var firewall (Zod direct):** Validate all env vars with Zod 4 directly in `src/env/server.ts` (`import "server-only"`) and `src/env/client.ts` (static `process.env.NEXT_PUBLIC_*` reads). Do **not** install `@t3-oss/env-nextjs`. `process.env` is banned everywhere else via oxlint.
- **Server-only + DTO boundary:** Every file under `src/server/**` and `src/features/*/server/**` must start with `import "server-only"`. Never pass raw database rows from RSC to `"use client"` components; project to explicit serializable DTOs.
- **Action-level authz:** Check auth & resource ownership inside `authedAction` middleware and server queries. Never rely on `proxy.ts` alone.
- **XSS / injection bans:** Ban `dangerouslySetInnerHTML`, `eval`, `new Function`, and unvalidated dynamic `href` schemes.
- **Pure `src/domain/**`:** Zero imports from `react`, `next`, `drizzle-orm`, or `src/server/**`.
- **No cross-feature deep imports:** Features must never import another feature's internals; move shared code to `src/domain/`, `src/lib/`, or `src/components/ui/`.
- **Explicit public return types:** Add explicit return types on exported functions in `src/domain/**`, `src/lib/**`, `queries.ts`, and `actions.ts`.
- **No `console.*` in `src/**`** (allowed in `scripts/**` and tests).

## Errors (`Result<T, E>`)

- Use `Result<T, E>` (`src/lib/result.ts`) for expected failures; reserve exceptions for unexpected bugs.
- Prefer discriminated unions over multi-boolean state flags (`isLoading`/`isError`/`data`).
- Enforce `switch-exhaustiveness-check` on `Result` and union switches.
