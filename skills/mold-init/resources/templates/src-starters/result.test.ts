import { describe, expect, it } from "vitest";
import { err, ok, type Result } from "#/lib/result.ts";

describe("Result helpers", () => {
  it("constructs discriminated ok and err values", () => {
    const success: Result<number, string> = ok(42);
    const failure: Result<number, string> = err("NOT_FOUND");

    expect(success).toEqual({ ok: true, value: 42 });
    expect(failure).toEqual({ ok: false, error: "NOT_FOUND" });
  });
});
