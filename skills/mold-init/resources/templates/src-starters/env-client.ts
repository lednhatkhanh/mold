import { z } from "zod";

const clientEnvSchema = z.object({
  // Add NEXT_PUBLIC_* variables here and map them statically below.
  NEXT_PUBLIC_APP_URL: z.url().optional(),
});

const parsed = clientEnvSchema.safeParse({
  NEXT_PUBLIC_APP_URL: process.env["NEXT_PUBLIC_APP_URL"],
});

if (!parsed.success) {
  const details = z.prettifyError(parsed.error);
  throw new Error(`Invalid client environment variables:\n${details}`);
}

export const clientEnv: z.infer<typeof clientEnvSchema> = parsed.data;
