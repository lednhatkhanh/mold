---
name: mold-add-auth
description: >-
  Adds Better Auth to a Mold Next.js/TypeScript project with exact-pinned versioning,
  better-auth/skills, optional safe-action-better-auth skill, Zod-direct server env
  validation, and authedAction middleware integration (no Better Auth MCP by default).
  Use when adding authentication to a Mold project.
---

# mold-add-auth

Add Better Auth cleanly to a Mold project.

## Rules

- **Skip Better Auth MCP globally:** `https://mcp.better-auth.com/mcp` is a docs-search server only. Rely on `better-auth/skills`, `https://better-auth.com/llms.txt` (`llms-full.txt`), and global `context7` MCP instead.
- **Exact-pin `better-auth`** in `pnpm-workspace.yaml` `catalog`.
- **Server-only wrapper:** Keep auth setup inside `src/server/auth.ts` starting with `import "server-only"`.
- **Action-level authz:** Never rely on `proxy.ts` alone. Always enforce auth and resource ownership inside `authedAction` and server queries.

## Steps

1. Install exact-pinned latest `better-auth` via pnpm and record it in `pnpm-workspace.yaml` `catalog`.
2. Install project skills:
   - `pnpm dlx skills add better-auth/skills -p -y`
   - If `next-safe-action/skills` is used, include `safe-action-better-auth` (still exclude `safe-action-forms`).
3. Add required auth secrets/URLs (e.g., `BETTER_AUTH_SECRET`, `BETTER_AUTH_URL`) to `src/env/server.ts` using Zod 4 directly.
4. Create `src/server/auth.ts` starting with `import "server-only"` (adapt from [resources/auth.ts.tmpl](./resources/auth.ts.tmpl)) and configure secondary storage (e.g. Redis) for rate limiting in production rather than in-memory state.
5. Replace the fail-closed `authedAction` stub in `src/lib/safe-action.ts` with [resources/safe-action-authed.ts.tmpl](./resources/safe-action-authed.ts.tmpl) so authenticated mutations receive typed `ctx.session`.
6. If Drizzle is installed, generate/commit the Better Auth schema and SQL migration via `drizzle-kit`.
7. Verify with `pnpm verify:fast` and run `node <mold-root>/scripts/check-global-skills.ts --project .` to confirm no duplicate skills.
