# Data, Validation, Dates & Forms Reference

## Validation (`zod`)

- Use **Zod 4** and depend on Standard Schema interfaces wherever a library accepts them.
- Reference docs: `https://zod.dev/llms.txt` and global `context7` MCP.
- Env vars use Zod 4 directly in `src/env/server.ts` and `src/env/client.ts` (no `@t3-oss/env-nextjs`).

## Server Actions (`next-safe-action`)

- Define shared clients in `src/lib/safe-action.ts` (`action` and `authedAction`).
- Every action lives in `src/features/<feature>/actions.ts`, declares `.inputSchema(zodSchema)`, enforces authz inside middleware/queries, returns plain serializable data, and invalidates via **typed cache tags** (`revalidateTag` / `updateTag`), never broad `revalidatePath("/")`.
- When installing `next-safe-action/skills`, **exclude `safe-action-forms`** (targets banned React Hook Form). Include `safe-action-better-auth` / `safe-action-tanstack-query` only when those packages are installed.

## Forms

- **One Zod schema, validated twice:** Shared `features/<f>/schema.ts` validates on both client and server. Server result is authoritative.
- **Trivial forms (1–3 fields, no live/dynamic fields):** React Aria `<Form>` + `useActionState` + Server Action.
- **Everything else:** Use **`@tanstack/react-form`** directly (`useForm`, `formOptions`, `createFormHook`, etc.) paired with `applyServerErrors` in `src/lib/form.ts` and shared fields in `src/components/ui/form/*`.
  - Do not install `react-hook-form`, `@hookform/*`, or `formik`.

## Date & Time (Native ES2026 `Temporal`)

- Use built-in **`globalThis.Temporal`** (native in Node 26+, Chrome 144+, Firefox 139+, Safari 2026, TypeScript 6+/7 `lib`).
- Do **not** install a polyfill by default (opt-in `@js-temporal/polyfill` only if explicitly targeting legacy Safari).
- Do not install `moment`, `date-fns`, or `dayjs`, and avoid `Date` arithmetic.

## Utilities (`es-toolkit`)

- **Native modern JS/TS first:** Prefer native APIs (`Object.groupBy`, `Set.prototype.union`/`intersection`/`difference`, `Array.prototype.at`, `structuredClone`, `toSorted`, `toReversed`, etc.) whenever plain TypeScript is clearer or equivalent.
- Use `es-toolkit` where native TS lacks clean primitives (`debounce`, `throttle`, `chunk`, `retry`, `isEqual`, `Mutex`, `groupBy` edge cases, etc.).
- Do not install `lodash`, `lodash/*`, or `lodash-es`.

## Opt-In Data & Auth

- **Drizzle ORM + `drizzle-kit`:** Use `mold-add-drizzle` (pnpm 12 native skill + CLI, **no MCP**).
- **Better Auth:** Use `mold-add-auth` (`better-auth/skills` + `https://better-auth.com/llms.txt`, **no MCP** by default).
