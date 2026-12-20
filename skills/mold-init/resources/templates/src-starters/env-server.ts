import "server-only";
import { z } from "zod";

const serverEnvSchema = z.object({
  NODE_ENV: z.enum(["development", "test", "production"]).default("development"),
  // Add server-only environment variables here.
});

const parsed = serverEnvSchema.safeParse(process.env);
if (!parsed.success) {
  const details = z.prettifyError(parsed.error);
  throw new Error(`Invalid server environment variables:\n${details}`);
}

export const serverEnv: z.infer<typeof serverEnvSchema> = parsed.data;
