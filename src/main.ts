import { createApp } from "vue";
import "@/assets/styles/reset.css";
import "@/assets/styles/tokens.css";
import "@/assets/styles/base.css";
import App from "@/App.vue";

function formatErrorDetail(err: unknown): string {
  if (err instanceof Error) {
    return err.stack || `${err.name}: ${err.message}`;
  }
  if (typeof err === "string") {
    return err;
  }
  try {
    return JSON.stringify(err, null, 2);
  } catch {
    return String(err);
  }
}

function renderInlineFallback(source: string, detail: string) {
  const host = document.body;
  if (!host) return;
  const fullText = [
    "QuietRead 启动诊断信息",
    `来源: ${source}`,
    `地址: ${window.location.href}`,
    `WebView: ${window.navigator.userAgent}`,
    "后端日志路径: %APPDATA%\\com.quietread.app\\logs\\startup.log",
    "",
    detail,
  ].join("\n");

  host.replaceChildren();
  const wrap = document.createElement("div");
  wrap.setAttribute("role", "alert");
  wrap.style.cssText =
    "position:fixed;inset:0;display:flex;align-items:center;justify-content:center;padding:24px;" +
    "background-color:#faf9f6;color:#262626;font-family:'Segoe UI','Microsoft YaHei UI',sans-serif;";

  const card = document.createElement("div");
  card.style.cssText =
    "width:100%;max-width:660px;padding:24px;background-color:#fdfcf9;border:1px solid #d3cdc0;border-radius:6px;";

  const heading = document.createElement("h1");
  heading.textContent = "界面未能正常启动";
  heading.style.cssText = "margin:0 0 10px;font-size:18px;font-weight:600;color:#9f3a38;";

  const pre = document.createElement("pre");
  pre.textContent = fullText;
  pre.style.cssText =
    "margin:0 0 16px;padding:12px;max-height:280px;overflow:auto;background-color:#f2f0ea;" +
    "border:1px solid #e5e1d8;border-radius:4px;font-family:Consolas,monospace;font-size:12px;" +
    "white-space:pre-wrap;word-break:break-word;user-select:text;";

  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.textContent = "复制错误信息";
  copyBtn.style.cssText =
    "height:32px;padding:0 14px;border:1px solid #5c5346;border-radius:4px;" +
    "background-color:#5c5346;color:#faf9f6;font-size:13px;cursor:pointer;";
  copyBtn.addEventListener("click", () => {
    void window.navigator.clipboard?.writeText(fullText).then(
      () => {
        copyBtn.textContent = "已复制";
      },
      () => {
        copyBtn.textContent = "复制失败";
      },
    );
  });

  card.append(heading, pre, copyBtn);
  wrap.appendChild(card);
  host.appendChild(wrap);
}

function reportStartupError(source: string, err: unknown, fatal: boolean) {
  if (window.__QUIETREAD_GUARD__) {
    window.__QUIETREAD_GUARD__.report(source, err, fatal);
    return;
  }
  const detail = formatErrorDetail(err);
  if (fatal || !window.__QUIETREAD_MOUNTED__) {
    renderInlineFallback(source, detail);
  }
}

// 若外部 startup-guard.js 未成功加载，则在入口处独立补挂全局异常监听
if (!window.__QUIETREAD_GUARD__) {
  window.addEventListener("error", (event) => {
    reportStartupError("window.error", event.error ?? event.message, !window.__QUIETREAD_MOUNTED__);
  });
  window.addEventListener("unhandledrejection", (event) => {
    reportStartupError("unhandledrejection", event.reason, !window.__QUIETREAD_MOUNTED__);
  });
}

let mountFailed = false;

try {
  const rootEl = document.getElementById("app");
  if (!rootEl) {
    throw new Error("未找到根节点 #app");
  }

  const app = createApp(App);
  app.config.errorHandler = (err, _instance, info) => {
    const isInitialRender = !window.__QUIETREAD_MOUNTED__ || rootEl.childElementCount === 0;
    if (isInitialRender) {
      mountFailed = true;
    }
    const detail = info ? `[Vue ${info}] ${formatErrorDetail(err)}` : err;
    console.error("[QuietRead Vue Error]", info, err);
    reportStartupError("vue.errorHandler", detail, isInitialRender);
  };

  app.mount(rootEl);

  if (!mountFailed && rootEl.childElementCount > 0) {
    window.__QUIETREAD_MOUNTED__ = true;
    window.__QUIETREAD_GUARD__?.markMounted();
  } else if (!mountFailed) {
    reportStartupError("vue.mount", "根组件挂载完成但页面节点为空", true);
  }
} catch (err) {
  mountFailed = true;
  reportStartupError("vue.bootstrap", err, true);
}
