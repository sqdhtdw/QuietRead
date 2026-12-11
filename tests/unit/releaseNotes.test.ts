import { describe, expect, it } from "vitest";
import { parseReleaseNotes, stripInlineMarkdown } from "@/utils/releaseNotes";

describe("releaseNotes Markdown 清洗渲染", () => {
  it("剥离标题、粗体、行内代码与链接标记并保留分段与列表缩进", () => {
    const raw = [
      "### 新增功能",
      "- **OPDS 书库**：支持 `Calibre` 与 [Komga](https://komga.org)",
      "  - 子项说明与 `QuietRead_1.1.0_x64-setup.exe`",
      "---",
      "> 普通提示段落",
    ].join("\r\n");

    const blocks = parseReleaseNotes(raw);
    expect(blocks).toEqual([
      { kind: "heading", text: "新增功能", indent: 0 },
      { kind: "bullet", text: "OPDS 书库：支持 Calibre 与 Komga", indent: 0 },
      { kind: "bullet", text: "子项说明与 QuietRead_1.1.0_x64-setup.exe", indent: 1 },
      { kind: "paragraph", text: "普通提示段落", indent: 0 },
    ]);
  });

  it("保留文件名中的下划线并在空文本时返回兜底文案", () => {
    expect(stripInlineMarkdown("下载 QuietRead_1.1.0_x64-setup.exe 即可")).toBe(
      "下载 QuietRead_1.1.0_x64-setup.exe 即可",
    );
    expect(parseReleaseNotes("   \n---  ")).toEqual([
      { kind: "paragraph", text: "包含体验优化与问题修复。", indent: 0 },
    ]);
  });
});
