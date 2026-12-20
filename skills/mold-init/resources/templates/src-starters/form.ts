// Helper mapping next-safe-action validationErrors onto a TanStack Form instance.
// Import useForm, formOptions, createFormHook, etc. directly from "@tanstack/react-form".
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
