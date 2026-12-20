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
  handleServerError(error) {
    if (error instanceof ActionError) {
      return error.code;
    }
    return "INTERNAL_ERROR" as const;
  },
});

// Wire session lookup inside `mold-add-auth` when Better Auth is enabled.
export const authedAction = action.use(async ({ next }) => {
  // Replace with real session verification:
  // const session = await getSession();
  // if (!session) throw new ActionError("UNAUTHENTICATED");
  // return next({ ctx: { session } });
  return next({ ctx: {} });
});
