import { describe, expect, it } from "vitest";
import { friendlyAppName } from "./appName";

describe("friendlyAppName", () => {
  it("names well-known system processes", () => {
    expect(friendlyAppName("com.apple.Virtualization.VirtualMachine")).toBe("a virtual machine (often Docker or a Linux VM)");
    expect(friendlyAppName("Vmmem")).toBe("a virtual machine (often WSL or Docker)");
  });
  it("shortens ids and program file names", () => {
    expect(friendlyAppName("com.example.PhotoHelper")).toBe("Photo Helper");
    expect(friendlyAppName("chrome.exe")).toBe("chrome");
    expect(friendlyAppName("Google Chrome")).toBe("Google Chrome");
  });
});
