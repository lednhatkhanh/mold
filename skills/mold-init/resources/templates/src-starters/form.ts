// Helpers mapping next-safe-action errors onto a TanStack Form instance.
// Import useForm, formOptions, createFormHook, etc. directly from "@tanstack/react-form".

export type ServerErrorMapTarget = {
  setErrorMap(errorMap: {
    onSubmit?: {
      form?: string;
      fields: Record<string, string>;
    };
  }): void;
};

function collectFieldErrors(
  node: unknown,
  prefix: string,
  fields: Record<string, string>,
): void {
  if (!node || typeof node !== "object") return;

  if (Array.isArray(node)) {
    for (let index = 0; index < node.length; index += 1) {
      const nextPrefix = prefix ? `${prefix}[${index}]` : `[${index}]`;
      collectFieldErrors(node[index], nextPrefix, fields);
    }
    return;
  }

  const record = node as Record<string, unknown>;
  const errors = record["_errors"];
  if (prefix && Array.isArray(errors) && typeof errors[0] === "string") {
    fields[prefix] = errors[0];
  }

  for (const [key, value] of Object.entries(record)) {
    if (key === "_errors") continue;
    const nextPrefix = prefix ? `${prefix}.${key}` : key;
    collectFieldErrors(value, nextPrefix, fields);
  }
}

export function applyServerErrors(
  formApi: ServerErrorMapTarget,
  validationErrors: Record<string, unknown>,
): void {
  const fields: Record<string, string> = {};
  collectFieldErrors(validationErrors, "", fields);

  const rootErrors = validationErrors["_errors"];
  const form =
    Array.isArray(rootErrors) && typeof rootErrors[0] === "string"
      ? rootErrors[0]
      : undefined;

  formApi.setErrorMap({
    onSubmit: {
      ...(form ? { form } : {}),
      fields,
    },
  });
}

export function applyActionError(
  formApi: ServerErrorMapTarget,
  serverError: string,
): void {
  formApi.setErrorMap({
    onSubmit: {
      form: serverError,
      fields: {},
    },
  });
}
