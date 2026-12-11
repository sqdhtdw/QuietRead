export interface ReleaseNoteBlock {
  kind: "heading" | "bullet" | "paragraph";
  text: string;
  indent: number;
}

const FALLBACK_NOTE = "包含体验优化与问题修复。";

/** 剥离常见行内 Markdown 语法，供纯文本插值安全渲染（避免 v-html） */
export function stripInlineMarkdown(raw: string): string {
  let text = raw;
  // 图片与链接保留可读文字
  text = text.replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1");
  text = text.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  // 行内代码
  text = text.replace(/`([^`]+)`/g, "$1");
  // 粗斜体、粗体、删除线、斜体（下划线形式避开标识符内部）
  text = text.replace(/\*\*\*([^*]+)\*\*\*/g, "$1");
  text = text.replace(/\*\*([^*]+)\*\*/g, "$1");
  text = text.replace(/(^|[^\w])__([^_]+)__(?=[^\w]|$)/g, "$1$2");
  text = text.replace(/~~([^~]+)~~/g, "$1");
  text = text.replace(/\*([^*\n]+)\*/g, "$1");
  text = text.replace(/(^|[^\w])_([^_\n]+)_(?=[^\w]|$)/g, "$1$2");
  // 反斜杠转义符号
  text = text.replace(/\\([\\`*_{}[\]()#+\-.!~>])/g, "$1");
  return text.trim();
}

/** 将 Release 更新说明清洗为结构化文本块，保留标题层级、列表缩进与分段 */
export function parseReleaseNotes(raw: string): ReleaseNoteBlock[] {
  const normalized = (raw || "").replace(/\r\n?/g, "\n").trim();
  if (!normalized) {
    return [{ kind: "paragraph", text: FALLBACK_NOTE, indent: 0 }];
  }

  const blocks: ReleaseNoteBlock[] = [];
  const lines = normalized.split("\n");
  for (const originalLine of lines) {
    const trimmed = originalLine.trim();
    if (!trimmed) continue;
    if (/^([-*_])\1{2,}$/.test(trimmed)) continue;

    const headingMatch = /^#{1,6}\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const text = stripInlineMarkdown(headingMatch[1]);
      if (text) blocks.push({ kind: "heading", text, indent: 0 });
      continue;
    }

    const bulletMatch = /^([ \t]*)(?:[-*+]|\d+[.)])\s+(.+)$/.exec(originalLine);
    if (bulletMatch) {
      const expandedSpaces = bulletMatch[1].replace(/\t/g, "  ").length;
      const indent = Math.min(2, Math.floor(expandedSpaces / 2));
      const text = stripInlineMarkdown(bulletMatch[2]);
      if (text) blocks.push({ kind: "bullet", text, indent });
      continue;
    }

    const quoteMatch = /^>\s*(.+)$/.exec(trimmed);
    const plain = stripInlineMarkdown(quoteMatch ? quoteMatch[1] : trimmed);
    if (plain) {
      blocks.push({ kind: "paragraph", text: plain, indent: 0 });
    }
  }

  if (blocks.length === 0) {
    return [{ kind: "paragraph", text: FALLBACK_NOTE, indent: 0 }];
  }
  return blocks;
}
