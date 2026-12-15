import { describe, expect, it } from "vitest";
import { isDesktopPlatform, isIosPlatform } from "@/utils/platform";

describe("platform detection", () => {
  it("identifies Windows desktop correctly", () => {
    const winNav = {
      userAgent:
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
      platform: "Win32",
      maxTouchPoints: 0,
    };
    expect(isIosPlatform(winNav)).toBe(false);
    expect(isDesktopPlatform(winNav)).toBe(true);
  });

  it("identifies iPhone and classic iPad UAs as iOS", () => {
    const iphoneNav = {
      userAgent:
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
      platform: "iPhone",
      maxTouchPoints: 5,
    };
    const ipadNav = {
      userAgent:
        "Mozilla/5.0 (iPad; CPU OS 16_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
      platform: "iPad",
      maxTouchPoints: 5,
    };
    expect(isIosPlatform(iphoneNav)).toBe(true);
    expect(isDesktopPlatform(iphoneNav)).toBe(false);
    expect(isIosPlatform(ipadNav)).toBe(true);
  });

  it("identifies iPadOS desktop-mode UA via MacIntel + touch points", () => {
    const ipadOsNav = {
      userAgent:
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
      platform: "MacIntel",
      maxTouchPoints: 5,
    };
    const macDesktopNav = {
      userAgent:
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
      platform: "MacIntel",
      maxTouchPoints: 0,
    };
    expect(isIosPlatform(ipadOsNav)).toBe(true);
    expect(isIosPlatform(macDesktopNav)).toBe(false);
    expect(isDesktopPlatform(macDesktopNav)).toBe(true);
  });
});
