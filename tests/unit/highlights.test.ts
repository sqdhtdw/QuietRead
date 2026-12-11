import { describe, expect, it } from "vitest";
import type { BookHighlight } from "@/types";
import {
  applyHighlightsToDom,
  escapeRegexLiteral,
  extractSelectionAnchor,
  unwrapHighlights,
} from "@/utils/highlights";

function makeHighlight(partial: Partial<BookHighlight> & Pick<BookHighlight, "id" | "quoteText">): BookHighlight {
  return {
    bookId: "0123456789abcdef01234567",
    chapterIndex: 0,
    prefixContext: "",
    suffixContext: "",
    color: "amber",
    note: "",
    createdAt: 1,
    updatedAt: 1,
    ...partial,
  };
}

describe("highlights DOM 工具", () => {
  it("按 prefixContext / suffixContext 精确消歧中文重复片段并保留段落、链接与图片结构", () => {
    const article = document.createElement("article");
    const p1 = document.createElement("p");
    p1.textContent = "清晨起风，山谷寂静无声。";
    const p2 = document.createElement("p");
    p2.append("暮色", document.createTextNode("起风"));
    const link = document.createElement("a");
    link.setAttribute("data-epub-href", "ch2.xhtml");
    link.textContent = "，远灯初亮。";
    p2.append(link);
    const img = document.createElement("img");
    img.src = "http://quietread.localhost/epub/book/pic.png";
    img.alt = "插图";
    const nav = document.createElement("nav");
    nav.className = "chapter-nav";
    nav.textContent = "暮色起风不应被标记";
    article.append(p1, p2, img, nav);
    document.body.appendChild(article);

    const hl = makeHighlight({
      id: "hl-second",
      quoteText: "起风",
      prefixContext: "暮色",
      suffixContext: "，远灯",
      color: "sage",
      note: "上下文消歧",
    });

    applyHighlightsToDom(article, [hl]);

    const marks = article.querySelectorAll<HTMLElement>("mark.reader-highlight");
    expect(marks.length).toBe(1);
    expect(marks[0].dataset.highlightId).toBe("hl-second");
    expect(marks[0].textContent).toBe("起风");
    expect(marks[0].classList.contains("is-sage")).toBe(true);
    expect(marks[0].classList.contains("has-note")).toBe(true);
    // 确认仅命中第二段，且不破坏 p / a / img / nav
    expect(p1.querySelector("mark")).toBeNull();
    expect(p2.querySelector("a[data-epub-href='ch2.xhtml']")?.textContent).toBe("，远灯初亮。");
    expect(article.querySelector("img")?.getAttribute("src")).toBe(
      "http://quietread.localhost/epub/book/pic.png",
    );
    expect(nav.querySelector("mark")).toBeNull();

    // 重绘与剥离后恢复干净文本节点且无残留 mark
    unwrapHighlights(article);
    expect(article.querySelectorAll("mark").length).toBe(0);
    expect(p2.textContent).toBe("暮色起风，远灯初亮。");
    article.remove();
  });

  it("同一文本节点多段高亮逆序包裹且跳过重叠区间", () => {
    const article = document.createElement("article");
    const p = document.createElement("p");
    p.textContent = "春风吹绿江南岸，明月何时照我还。";
    article.appendChild(p);
    document.body.appendChild(article);

    applyHighlightsToDom(article, [
      makeHighlight({ id: "h1", quoteText: "江南岸", color: "amber" }),
      // 与 h1 重叠，应跳过避免嵌套拆坏 DOM
      makeHighlight({ id: "h-overlap", quoteText: "绿江南", color: "rose" }),
      makeHighlight({ id: "h2", quoteText: "明月何时", color: "rose" }),
    ]);

    const marks = Array.from(article.querySelectorAll<HTMLElement>("mark.reader-highlight"));
    expect(marks.map((m) => m.dataset.highlightId)).toEqual(["h1", "h2"]);
    expect(marks.map((m) => m.textContent)).toEqual(["江南岸", "明月何时"]);
    expect(p.textContent).toBe("春风吹绿江南岸，明月何时照我还。");

    // 跨内联节点重复重绘幂等
    applyHighlightsToDom(article, [
      makeHighlight({ id: "h2", quoteText: "明月何时", color: "sage" }),
    ]);
    const afterMarks = article.querySelectorAll<HTMLElement>("mark.reader-highlight");
    expect(afterMarks.length).toBe(1);
    expect(afterMarks[0].classList.contains("is-sage")).toBe(true);
    article.remove();
  });

  it("extractSelectionAnchor 准确提取选中区间与前后文并转义正则元字符", () => {
    const article = document.createElement("article");
    const p = document.createElement("p");
    p.textContent = "前置内容[广告.测试(1)+$*]后置内容";
    article.appendChild(p);
    document.body.appendChild(article);

    const textNode = p.firstChild as Text;
    const range = document.createRange();
    range.setStart(textNode, 4);
    range.setEnd(textNode, 17);
    range.getBoundingClientRect = () => new DOMRect(100, 200, 120, 20);
    // jsdom 未完整实现 Range.intersectsNode，补齐轻量兼容
    range.intersectsNode = (node: Node) => node === textNode;

    const sel = window.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(range);

    const anchor = extractSelectionAnchor(article, sel);
    expect(anchor).not.toBeNull();
    expect(anchor?.quoteText).toBe("[广告.测试(1)+$*]");
    expect(anchor?.prefixContext).toBe("前置内容");
    expect(anchor?.suffixContext).toBe("后置内容");

    const escaped = escapeRegexLiteral(anchor!.displayText);
    expect(new RegExp(escaped).test(p.textContent!)).toBe(true);
    expect(new RegExp(escaped).test("[广告X测试(1)+$*]")).toBe(false);

    sel?.removeAllRanges();
    article.remove();
  });
});
