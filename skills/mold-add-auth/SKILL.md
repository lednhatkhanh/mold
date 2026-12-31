---
name: mold-add-auth
description: >-
  Adds Better Auth to a Mold Next.js/TypeScript project with exact-pinned versioning,
  Antigravity-only better-auth/skills, optional safe-action-better-auth skill,
  Zod-direct server env validation, and authedAction middleware integration (no
  Better Auth MCP by default). Use when adding Better Auth or user authentication to a Next.js/TypeScript project (even if Mold is not mentioned).
---

# mold-add-auth

Add Better Auth cleanly to a Mold Next.js project.

## Rules

- **Skip Better Auth MCP globally:** `https://mcp.better-auth.com/mcp` is a docs-search server only. Rely on `better-auth/skills`, `https://better-auth.com/llms.txt` (`llms-full.txt`), and global `context7` MCP instead.
- **Exact-pin `better-auth`** in `pnpm-workspace.yaml` `catalog`.
- **Server-only wrapper:** Keep auth setup inside `src/server/auth.ts` starting with `import "server-only"`.
- **Action-level authz:** Never rely on `proxy.ts` alone. Always enforce auth and resource ownership inside `authedAction` and server queries.

## Steps

1. Run `<mold-root>/bin/mold add auth --target . --force --install` to exact-pin `better-auth` in `pnpm-workspace.yaml` `catalog:`, scaffold `src/server/auth.ts` and `src/lib/safe-action.ts` (`authedAction` wired to real sessions), install deps, and install `better-auth/skills` with `-a antigravity -p -y`.
2. If `next-safe-action/skills` is used, include `safe-action-better-auth` (still exclude `safe-action-forms` and pass `-a antigravity`).
3. Add required auth secrets/URLs (`BETTER_AUTH_SECRET`, `BETTER_AUTH_URL`) to `src/env/server.ts` using Zod 4 directly.
4. Configure secondary storage (e.g. Redis) for rate limiting in production rather than in-memory state.
5. If Drizzle is installed, generate/commit the Better Auth schema and SQL migration via `drizzle-kit`.
6. Verify with `pnpm verify:fast` and run `<mold-root>/bin/mold check-skills --project .` to confirm zero duplicate skills.
