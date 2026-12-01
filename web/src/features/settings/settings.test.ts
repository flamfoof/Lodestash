import { describe, expect, it } from "vitest";
import { previewCap, taggerAnswer, testTitle } from "./settings";

describe("testTitle — what CLOUD TAGGING's Test sends to a remote endpoint (KANBAN R18)", () => {
  it("says a picture goes, not text alone, and that it is not one of the person's files", () => {
    const title = testTitle("api.example.com");
    expect(title).toContain("api.example.com");
    expect(title).toContain("256 px sample picture");
    expect(title).toContain("never one of your files");
    expect(title).not.toContain("text request");
  });
});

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

describe("previewCap — STORAGE's preview cache against its cap (designs 3 §3)", () => {
  const MB = 1024 ** 2;
  const GB = 1024 ** 3;

  it("is green with the headroom while the cache is well under the cap", () => {
    expect(previewCap(8, 3 * MB)).toEqual({ share: (3 * MB) / (8 * GB), tone: "success", free: "8.0 GB free" });
  });

  it("is amber past 80 % of the cap", () => {
    expect(previewCap(8, 7 * GB)).toMatchObject({ tone: "warning", free: "1.0 GB free" });
  });

  it("is red, full, and says by how much once over", () => {
    expect(previewCap(1, 1.5 * GB)).toEqual({ share: 1, tone: "danger", free: "over by 0.5 GB" });
  });
});