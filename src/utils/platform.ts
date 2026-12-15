/**
 * 轻量运行平台识别：区分 iOS / iPadOS 移动端与桌面端，用于隐藏桌面窗口控制按钮与跳过桌面专属插件调用。
 */
export function isIosPlatform(nav?: Pick<Navigator, "userAgent" | "platform" | "maxTouchPoints">): boolean {
  const target = nav ?? (typeof navigator !== "undefined" ? navigator : undefined);
  if (!target) return false;

  const ua = target.userAgent ?? "";
  if (/iPhone|iPad|iPod/i.test(ua)) {
    return true;
  }
  // 兼容 iPadOS 13+ 默认上报桌面 Safari UA 的场景
  const platform = target.platform ?? "";
  const touchPoints = typeof target.maxTouchPoints === "number" ? target.maxTouchPoints : 0;
  return platform === "MacIntel" && touchPoints > 1;
}

export function isDesktopPlatform(
  nav?: Pick<Navigator, "userAgent" | "platform" | "maxTouchPoints">,
): boolean {
  return !isIosPlatform(nav);
}
