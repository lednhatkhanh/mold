"use client";

import type { ReactNode } from "react";
import {
  FieldError,
  Input,
  Label,
  Text,
  TextField as AriaTextField,
  type TextFieldProps as AriaTextFieldProps,
} from "react-aria-components";
import { cn } from "#/lib/cn.ts";

export type TextFieldProps = Omit<AriaTextFieldProps, "className" | "children"> & {
  readonly label: string;
  readonly description?: string | undefined;
  readonly errorMessage?: string | undefined;
  readonly placeholder?: string | undefined;
  readonly className?: string | undefined;
};

export function TextField({
  label,
  description,
  errorMessage,
  placeholder,
  className,
  ...props
}: TextFieldProps): ReactNode {
  return (
    <AriaTextField
      {...props}
      isInvalid={Boolean(errorMessage) || Boolean(props.isInvalid)}
      className={cn("flex flex-col gap-1.5", className)}
    >
      <Label className="text-sm font-medium text-foreground">{label}</Label>
      <Input
        {...(placeholder !== undefined ? { placeholder } : {})}
        className="h-10 rounded-md border border-border bg-surface px-3 text-sm text-surface-foreground placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
      />
      {description ? (
        <Text slot="description" className="text-xs text-muted-foreground">
          {description}
        </Text>
      ) : null}
      <FieldError className="text-xs text-destructive">{errorMessage}</FieldError>
    </AriaTextField>
  );
}
