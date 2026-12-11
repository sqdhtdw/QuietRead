/* 独立 ES5 启动守卫：同源脚本满足 CSP default-src 'self'，兼容旧版 WebView2 */
(function () {
  if (window.__QUIETREAD_GUARD__) {
    return;
  }

  var MAX_ENTRIES = 8;
  var MOUNT_TIMEOUT_MS = 5000;
  var entries = [];
  var shown = false;
  var overlayEl = null;
  var detailEl = null;
  var summaryEl = null;
  var mountTimer = null;

  window.__QUIETREAD_MOUNTED__ = false;

  function safeString(value) {
    if (value === null) return "null";
    if (value === undefined) return "undefined";
    if (typeof value === "string") return value;
    if (typeof value === "number" || typeof value === "boolean") return String(value);
    if (value instanceof Error) {
      return value.stack || value.name + ": " + value.message;
    }
    if (typeof value === "object") {
      try {
        if (typeof value.message === "string") {
          var code = typeof value.code === "string" ? "[" + value.code + "] " : "";
          var stack = typeof value.stack === "string" ? "\n" + value.stack : "";
          return code + value.message + stack;
        }
        return JSON.stringify(value, null, 2);
      } catch (_err) {
        return Object.prototype.toString.call(value);
      }
    }
    return String(value);
  }

  function formatTimestamp() {
    try {
      return new Date().toISOString();
    } catch (_err) {
      return String(Date.now());
    }
  }

  function invokeTauriWindow(command) {
    try {
      var internals = window.__TAURI_INTERNALS__;
      if (internals && typeof internals.invoke === "function") {
        var result = internals.invoke(command, { label: "main" });
        if (result && typeof result.catch === "function") {
          result.catch(function () {});
        }
        return true;
      }
    } catch (_err) {
      // 忽略非 Tauri 或桥接未就绪场景
    }
    return false;
  }

  function buildReportText() {
    var lines = [
      "QuietRead 启动诊断信息",
      "时间: " + formatTimestamp(),
      "地址: " + String(window.location ? window.location.href : ""),
      "WebView: " + String(window.navigator ? window.navigator.userAgent : ""),
      "Tauri 桥接: " + (window.__TAURI_INTERNALS__ ? "可用" : "不可用"),
      "前端挂载状态: " + (window.__QUIETREAD_MOUNTED__ ? "已挂载" : "未完成挂载"),
      "后端日志路径: %APPDATA%\\com.quietread.app\\logs\\startup.log",
      "",
    ];
    for (var i = 0; i < entries.length; i += 1) {
      lines.push("--- 记录 " + (i + 1) + " [" + entries[i].time + "] " + entries[i].source + " ---");
      lines.push(entries[i].detail);
      lines.push("");
    }
    return lines.join("\n");
  }

  function fallbackCopy(text) {
    try {
      var textarea = document.createElement("textarea");
      textarea.value = text;
      textarea.setAttribute("readonly", "readonly");
      textarea.style.cssText = "position:fixed;left:-9999px;top:0;opacity:0;";
      document.body.appendChild(textarea);
      textarea.focus();
      textarea.select();
      var ok = document.execCommand("copy");
      document.body.removeChild(textarea);
      return Boolean(ok);
    } catch (_err) {
      return false;
    }
  }

  function copyReport(button) {
    var text = buildReportText();
    function setFeedback(label) {
      button.textContent = label;
      window.setTimeout(function () {
        button.textContent = "复制错误信息";
      }, 1800);
    }
    if (window.navigator && window.navigator.clipboard && window.navigator.clipboard.writeText) {
      window.navigator.clipboard.writeText(text).then(
        function () {
          setFeedback("已复制");
        },
        function () {
          setFeedback(fallbackCopy(text) ? "已复制" : "复制失败");
        }
      );
      return;
    }
    setFeedback(fallbackCopy(text) ? "已复制" : "复制失败");
  }

  function isAppRootEmpty() {
    var root = document.getElementById("app");
    return !root || root.childNodes.length === 0 || root.clientHeight === 0;
  }

  function mountOverlay() {
    if (overlayEl) {
      return true;
    }
    if (!document.body) {
      return false;
    }

    var container = document.createElement("div");
    container.id = "quietread-startup-fallback";
    container.setAttribute("role", "alert");
    container.style.cssText =
      "position:fixed;inset:0;z-index:2147483647;display:flex;flex-direction:column;" +
      "background-color:#faf9f6;color:#262626;" +
      "font-family:'Segoe UI','Microsoft YaHei UI',sans-serif;font-size:14px;line-height:1.6;" +
      "box-sizing:border-box;user-select:text;";

    var topbar = document.createElement("div");
    topbar.setAttribute("data-tauri-drag-region", "");
    topbar.style.cssText =
      "height:40px;flex-shrink:0;display:flex;align-items:center;justify-content:space-between;" +
      "padding:0 8px 0 16px;border-bottom:1px solid #e5e1d8;background-color:#f2f0ea;" +
      "user-select:none;";

    var brand = document.createElement("span");
    brand.setAttribute("data-tauri-drag-region", "");
    brand.textContent = "QuietRead · 启动诊断";
    brand.style.cssText = "font-size:13px;font-weight:500;color:#262626;";

    var closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.textContent = "关闭";
    closeBtn.style.cssText =
      "height:28px;padding:0 12px;border:1px solid #d3cdc0;border-radius:4px;" +
      "background-color:#fdfcf9;color:#262626;font-size:12px;cursor:pointer;";
    closeBtn.addEventListener("click", function () {
      if (!invokeTauriWindow("plugin:window|close")) {
        window.close();
      }
    });

    topbar.appendChild(brand);
    topbar.appendChild(closeBtn);

    var main = document.createElement("div");
    main.style.cssText =
      "flex:1;overflow:auto;display:flex;align-items:center;justify-content:center;padding:24px;" +
      "box-sizing:border-box;";

    var card = document.createElement("div");
    card.style.cssText =
      "width:100%;max-width:680px;background-color:#fdfcf9;border:1px solid #d3cdc0;" +
      "border-radius:6px;padding:24px;box-sizing:border-box;";

    var title = document.createElement("h1");
    title.textContent = "界面未能正常启动";
    title.style.cssText =
      "margin:0 0 8px 0;font-size:18px;font-weight:600;color:#9f3a38;line-height:1.35;";

    var summary = document.createElement("p");
    summary.style.cssText = "margin:0 0 12px 0;font-size:13px;color:#524e48;";

    var logHint = document.createElement("p");
    logHint.textContent =
      "可复制下方诊断信息反馈排查；若涉及后端初始化异常，请同时查看 %APPDATA%\\com.quietread.app\\logs\\startup.log。";
    logHint.style.cssText = "margin:0 0 14px 0;font-size:12px;color:#73706a;";

    var pre = document.createElement("pre");
    pre.style.cssText =
      "margin:0 0 16px 0;padding:12px;max-height:280px;overflow:auto;" +
      "background-color:#f2f0ea;border:1px solid #e5e1d8;border-radius:4px;" +
      "font-family:Consolas,'Cascadia Mono',monospace;font-size:12px;line-height:1.5;" +
      "color:#262626;white-space:pre-wrap;word-break:break-word;box-sizing:border-box;";

    var actions = document.createElement("div");
    actions.style.cssText = "display:flex;align-items:center;gap:10px;flex-wrap:wrap;";

    var copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.textContent = "复制错误信息";
    copyBtn.style.cssText =
      "height:32px;padding:0 14px;border:1px solid #5c5346;border-radius:4px;" +
      "background-color:#5c5346;color:#faf9f6;font-size:13px;cursor:pointer;";
    copyBtn.addEventListener("click", function () {
      copyReport(copyBtn);
    });

    var reloadBtn = document.createElement("button");
    reloadBtn.type = "button";
    reloadBtn.textContent = "重新加载";
    reloadBtn.style.cssText =
      "height:32px;padding:0 14px;border:1px solid #d3cdc0;border-radius:4px;" +
      "background-color:#fdfcf9;color:#262626;font-size:13px;cursor:pointer;";
    reloadBtn.addEventListener("click", function () {
      window.location.reload();
    });

    actions.appendChild(copyBtn);
    actions.appendChild(reloadBtn);

    card.appendChild(title);
    card.appendChild(summary);
    card.appendChild(logHint);
    card.appendChild(pre);
    card.appendChild(actions);

    main.appendChild(card);
    container.appendChild(topbar);
    container.appendChild(main);
    document.body.appendChild(container);

    overlayEl = container;
    summaryEl = summary;
    detailEl = pre;
    return true;
  }

  function render() {
    if (!shown) {
      return;
    }
    if (!mountOverlay()) {
      document.addEventListener(
        "DOMContentLoaded",
        function () {
          render();
        },
        { once: true }
      );
      return;
    }
    var first = entries[0];
    if (summaryEl && first) {
      var firstLine = first.detail.split("\n")[0];
      summaryEl.textContent = "错误来源：" + first.source + " — " + firstLine;
    }
    if (detailEl) {
      detailEl.textContent = buildReportText();
    }
    invokeTauriWindow("plugin:window|show");
  }

  function report(source, errorLike, fatal) {
    var detail = safeString(errorLike).trim() || "未知错误";
    var time = formatTimestamp();
    if (entries.length < MAX_ENTRIES) {
      entries.push({ time: time, source: source || "runtime", detail: detail });
    }
    if (fatal || shown || !window.__QUIETREAD_MOUNTED__ || isAppRootEmpty()) {
      shown = true;
      render();
    }
  }

  function markMounted() {
    window.__QUIETREAD_MOUNTED__ = true;
    if (mountTimer !== null) {
      window.clearTimeout(mountTimer);
      mountTimer = null;
    }
  }

  window.addEventListener(
    "error",
    function (event) {
      var target = event && event.target;
      if (target && target !== window && target.tagName) {
        var tag = String(target.tagName).toUpperCase();
        if (tag === "SCRIPT" || tag === "LINK") {
          var url = target.src || target.href || "(未知路径)";
          report("静态资源加载失败 (" + tag + ")", "无法加载资源：" + url, true);
        }
        return;
      }
      var loc = "";
      if (event && event.filename) {
        loc = "\n位置: " + event.filename + ":" + (event.lineno || 0) + ":" + (event.colno || 0);
      }
      var payload = event && event.error ? safeString(event.error) : safeString(event && event.message);
      report("window.error", payload + loc, !window.__QUIETREAD_MOUNTED__);
    },
    true
  );

  window.addEventListener("unhandledrejection", function (event) {
    var reason = event ? event.reason : "Promise 被拒绝且未提供原因";
    report("unhandledrejection", reason, !window.__QUIETREAD_MOUNTED__);
  });

  mountTimer = window.setTimeout(function () {
    mountTimer = null;
    if (!window.__QUIETREAD_MOUNTED__ && !shown) {
      report(
        "启动超时",
        "应用前端在 " +
          MOUNT_TIMEOUT_MS / 1000 +
          " 秒内未能完成初始化挂载。常见原因包括 WebView2 版本过旧、脚本被拦截或主资源加载异常。",
        true
      );
    }
  }, MOUNT_TIMEOUT_MS);

  window.__QUIETREAD_GUARD__ = {
    report: report,
    markMounted: markMounted,
  };
})();
