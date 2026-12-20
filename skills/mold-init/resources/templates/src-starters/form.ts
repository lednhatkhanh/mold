"use client";

import type { StandardSchemaV1 } from "@standard-schema/spec";
import { useForm } from "@tanstack/react-form";
import { useAction } from "next-safe-action/hooks";

// Single boundary where TanStack Form meets next-safe-action.
// Adapt the exact generics to the installed versions of @tanstack/react-form and next-safe-action.
export function applyServerErrors(
  formApi: { setErrorMap: (map: unknown) => void },
  validationErrors: Record<string, unknown>,
): void {
  const fields: Record<string, string> = {};
  for (const [key, value] of Object.entries(validationErrors)) {
    if (key === "_errors") continue;
    if (value && typeof value === "object" && "_errors" in value) {
      const messages = value._errors;
      if (Array.isArray(messages) && typeof messages[0] === "string") {
        fields[key] = messages[0];
      }
    }
  }
  const formErrors = validationErrors["_errors"];
  const form = Array.isArray(formErrors) && typeof formErrors[0] === "string" ? formErrors[0] : undefined;
  formApi.setErrorMap({ onSubmit: { ...(form ? { form } : {}), fields } });
}

export function useActionForm<TSchema extends StandardSchemaV1, TResult>(opts: {
  schema: TSchema;
  action: Parameters<typeof useAction>[0];
  defaultValues: StandardSchemaV1.InferInput<TSchema>;
  onSuccess?: (data: TResult) => void;
}) {
  const { executeAsync, isPending } = useAction(opts.action);
  const form = useForm({
    defaultValues: opts.defaultValues,
    validators: {
      onChange: opts.schema,
      onSubmit: opts.schema,
    },
    onSubmit: async ({ value, formApi }) => {
      const res = await executeAsync(value as never);
      if (res?.validationErrors) {
        applyServerErrors(formApi, res.validationErrors as Record<string, unknown>);
        return;
      }
      if (res?.serverError) {
        formApi.setErrorMap({ onSubmit: { form: String(res.serverError) } });
        return;
      }
      if (res?.data !== undefined) {
        opts.onSuccess?.(res.data as TResult);
      }
    },
  });

  return { form, isPending };
}
