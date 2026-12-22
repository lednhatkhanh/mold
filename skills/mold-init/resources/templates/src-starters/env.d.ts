// Augment NodeJS.ProcessEnv for static dot-notation access under noPropertyAccessFromIndexSignature.
// Keep keys in sync with src/env/client.ts (NEXT_PUBLIC_*) and src/env/server.ts.
declare global {
  namespace NodeJS {
    interface ProcessEnv {
      NEXT_PUBLIC_APP_URL?: string;
    }
  }
}

export {};
