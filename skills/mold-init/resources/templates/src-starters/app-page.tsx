import type { ReactNode } from "react";

export default function HomePage(): ReactNode {
  return (
    <main className="mx-auto flex min-h-screen max-w-3xl flex-col justify-center gap-4 px-6 py-16">
      <h1 className="text-3xl font-semibold tracking-tight text-foreground">__PROJECT_NAME__</h1>
      <p className="text-base text-muted-foreground">
        Scaffolded with Mold v2.2 — strict TypeScript, Oxlint + @shadcn/lint, Oxfmt, React Aria,
        Tailwind CSS v4, and Next.js Cache Components.
      </p>
    </main>
  );
}
