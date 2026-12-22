import { createSafeActionClient } from "next-safe-action";

export class ActionError extends Error {
  readonly code: string;

  constructor(code: string, message?: string) {
    super(message ?? code);
    this.name = "ActionError";
    this.code = code;
  }
}

export const action = createSafeActionClient({
  handleServerError(error: Error): string {
    if (error instanceof ActionError) {
      return error.code;
    }
    return "INTERNAL_ERROR";
  },
});

// Fails closed until `mold-add-auth` wires real session verification.
export const authedAction = action.use(async () => {
  throw new ActionError(
    "AUTH_NOT_CONFIGURED",
    "Authentication is not configured yet. Run mold-add-auth before using authedAction.",
  );
});
