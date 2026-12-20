# UI & State Reference

## Styling & Primitives

- **Tailwind CSS v4:** Define design tokens in CSS (`@theme`). Avoid raw colors and arbitrary values.
- **`cn` package:** Export `cn` from `src/lib/cn.ts` (`export { cn } from "cn"`). Do not install `clsx`, `tailwind-merge`, or `classnames`.
- **`@shadcn/lint`:** Wire into `.oxlintrc.json` via `jsPlugins` to enforce design-system policies with agent-friendly error guidance.
- **React Aria (`react-aria-components` + `react-aria`):** Only UI primitive and interaction hook layer. Do not install `@radix-ui/*`, `@base-ui/*`, or `@headlessui/*`. Build own components in `src/components/ui/*`.
- **foxact:** Re-export used hooks through `src/lib/hooks/index.ts` (`"use client"`). Never import `foxact/*` directly outside `src/lib/hooks/**`. Do not install `usehooks-ts`, `react-use`, or `@uidotdev/usehooks`.

## State Hierarchy (in order of preference)

1. **Server data for first render:** React Server Components + Cache Components (`'use cache'`).
2. **Shareable UI state (filters, tabs, pagination, search):** URL via **`nuqs`** (Zod parsers + `NuqsAdapter` in root layout).
3. **Client-interactive server data (polling, infinite lists, optimistic UI):** **TanStack Query v5** (opt-in).
4. **Form state:** **TanStack Form** (`@tanstack/react-form`, with `#/lib/form.ts` `applyServerErrors` helper) or plain React Aria `<Form>` + `useActionState` for trivial 1–3 field forms.
5. **Truly global client-only UI state (theme, shell):** **Jotai** (opt-in only — ask *"might foxact `createContextState` or `useLocalStorage` be enough?"*). Always wrap in a per-request `<Provider>`; never store user data in module-level atoms.
6. **Local component state:** `useState` / `useReducer`.

## React & Rendering Discipline

- **No manual `useMemo` / `useCallback` / `React.memo` by default:** The Rust React Compiler owns memoization; manual memoization requires a justifying comment.
- **Strict `useEffect` discipline ("You Might Not Need an Effect"):** Never use `useEffect` for derived state, data fetching, hydration-mismatch band-aids, or resetting state on prop change. Use derived values, `key` props, RSC, TanStack Query, or `foxact` `useSyncExternalStore` / `noSSR()`.
- **Explicit `<Suspense>` boundaries:** Wrap async RSC reads, `useSearchParams` / `nuqs` readers, and `foxact` `noSSR()` components in intentional `<Suspense>` fallbacks.
- **Hydration safety:** Never read `window`, `localStorage`, or `matchMedia` during render.
