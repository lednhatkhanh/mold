"use client";

// Curated facade over foxact. Components import from "#/lib/hooks/index.ts", never "foxact/*".
// If foxact ever stalls, copy the needed MIT hooks here with zero call-site changes.
export { useIsClient } from "foxact/use-is-client";
export { useLocalStorage } from "foxact/use-local-storage";
export { createContextState } from "foxact/context-state";
export { noSSR } from "foxact/no-ssr";
