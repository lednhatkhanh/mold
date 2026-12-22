import { describe, expect, it } from "vitest";
import { applyActionError, applyServerErrors, type ServerErrorMapTarget } from "#/lib/form.ts";

describe("applyServerErrors", () => {
  it("flattens top-level, nested object, and array validation errors", () => {
    let captured: unknown;
    const target: ServerErrorMapTarget = {
      setErrorMap(map) {
        captured = map;
      },
    };

    applyServerErrors(target, {
      _errors: ["Form failed"],
      email: { _errors: ["Invalid email"] },
      profile: {
        name: { _errors: ["Required"] },
      },
      items: [{ title: { _errors: ["Too short"] } }],
    });

    expect(captured).toEqual({
      onSubmit: {
        form: "Form failed",
        fields: {
          email: "Invalid email",
          "profile.name": "Required",
          "items[0].title": "Too short",
        },
      },
    });
  });

  it("maps top-level server errors via applyActionError", () => {
    let captured: unknown;
    const target: ServerErrorMapTarget = {
      setErrorMap(map) {
        captured = map;
      },
    };

    applyActionError(target, "INTERNAL_ERROR");
    expect(captured).toEqual({
      onSubmit: {
        form: "INTERNAL_ERROR",
        fields: {},
      },
    });
  });
});
