import { describe, expect, it } from "vitest";
import { fromModel, understand } from "./brain";

describe("built-in rules", () => {
  it("routes requests to jobs", () => {
    expect(understand("my laptop is slow")).toMatchObject({ kind: "job", job: "speed" });
    expect(understand("my disk is full")).toMatchObject({ kind: "job", job: "storage" });
    expect(understand("scan for viruses")).toMatchObject({ kind: "job", job: "scan" });
  });

  it("learns a name", () => {
    expect(understand("call me sam")).toMatchObject({ kind: "name", name: "Sam" });
  });

  it("turns unknown model jobs into plain talk", () => {
    expect(fromModel({ kind: "job", job: "format_disk", reply: "ok" })).toEqual({ kind: "unknown", reply: "ok" });
  });
});
