"use client";

import type { ReactNode } from "react";
import { TextField, type TextFieldProps } from "#/components/ui/text-field.tsx";

export type FormFieldLike = {
  readonly name: string;
  readonly state: {
    readonly value: string;
    readonly meta: {
      readonly errors: readonly unknown[];
    };
  };
  handleBlur(): void;
  handleChange(value: string): void;
};

export type FormTextFieldProps = Omit<
  TextFieldProps,
  "name" | "value" | "onChange" | "onBlur" | "errorMessage"
> & {
  readonly field: FormFieldLike;
};

function formatFieldError(errors: readonly unknown[]): string | undefined {
  const first = errors[0];
  if (typeof first === "string") return first;
  if (first && typeof first === "object" && "message" in first && typeof first.message === "string") {
    return first.message;
  }
  return undefined;
}

export function FormTextField({ field, ...props }: FormTextFieldProps): ReactNode {
  return (
    <TextField
      {...props}
      name={field.name}
      value={field.state.value}
      onBlur={() => field.handleBlur()}
      onChange={(value) => field.handleChange(value)}
      errorMessage={formatFieldError(field.state.meta.errors)}
    />
  );
}
