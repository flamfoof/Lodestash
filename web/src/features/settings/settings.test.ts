import { describe, expect, it } from "vitest";
import { taggerAnswer } from "./settings";

describe("taggerAnswer — CLOUD TAGGING's Test, answered (designs 2 §16)", () => {
  it("names the endpoint's host and port, the reply, and that a loopback endpoint needed no permission", () => {
    expect(taggerAnswer({ ok: true, endpoint: "http://localhost:11434/v1", reply: "ready" })).toBe("Answered from localhost:11434: ready — on this machine, so no permission is needed");
  });

  it("says nothing about permission for a remote endpoint", () => {
    expect(taggerAnswer({ ok: true, endpoint: "https://api.example.com/v1", reply: "ok" })).toBe("Answered from api.example.com: ok");
  });

  it("is the engine's own error when the test failed", () => {
    expect(taggerAnswer({ ok: false, error: "No API key set." })).toBe("No API key set.");
    expect(taggerAnswer({ ok: false })).toBe("No answer");
  });
});
