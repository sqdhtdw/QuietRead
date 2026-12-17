# QuietRead 技术架构与产品规格文档（SPEC）

> 本文档为 **QuietRead**（Windows 桌面端极简本地小说阅读器）的设计基准与后续 Step 2～Step 6 开发的唯一准绳。凡涉及目录调整、表结构变更、Command 签名改动或依赖增删，均须先更新本文档再修改代码。

---

## 1. 项目定位与实测基准环境

### 1.1 产品定位
- **项目名称**：QuietRead（当前版本：`2.0.1`）
- **目标平台**：Windows 10 / Windows 11（x86_64，WebView2）为主端；同步支持 iOS 15+（`aarch64-apple-ios`，WKWebView）跨平台后端条件编译与免签名 `.ipa` 云端侧载出包（移动端专属触控交互与安全区排版在后续独立阶段适配）
- **核心理念**：参考 **Typora** 与 **Apple Books**，打造安静、克制、高留白、低干扰的轻量级本地小说阅读器，让正文始终处于视觉绝对中心，同时兼顾大体积 TXT（数十 MB、上万章）与标准 EPUB 图文书的流畅阅读。
- **数据原则**：本地优先、离线可读；个人书库、缓存与 SQLite 数据库仅存于本机应用数据目录，严禁上传或纳入 Git 版本控制（仅应用内更新按需请求 GitHub Releases 公开清单）。

### 1.2 实测本地开发环境
- **Rust**：`rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)`
- **Target**：`x86_64-pc-windows-msvc`
- **C/C++ 工具链**：Visual Studio Build Tools 2022（MSVC `14.44.35207`，`Hostx64\x64\cl.exe`）
- **Node.js**：`v18.20.4`（注意：前端构建工具需锁定兼容 Node 18 的 **Vite 5.x** 与 `@vitejs/plugin-vue` 5.x，不引入要求 Node 20+ 的 Vite 6/7）
- **包管理器**：`yarn 1.22.22`（全项目统一使用 `yarn` 与 `yarn.lock`，禁止混用 `npm`/`pnpm`）

---

## 2. 技术栈、核心依赖与权限配置

### 2.1 前端技术栈
| 类别 | 选型 | 约束说明 |
| --- | --- | --- |
| 应用框架 | Vue 3 (`<script setup lang="ts">`) | 严格 TypeScript，禁止无理由 `any` |
| 构建工具 | Vite 5.x | 兼容本机 `node v18.20.4` |
| 状态管理 | 轻量 Composition API Stores（或 Pinia） | 优先轻量模块化 `reactive`/`ref` 或单一版本 Pinia，避免过度封装 |
| 样式方案 | 原生 CSS + CSS Custom Properties（Token 体系） | 零运行时样式开销，主题切换仅替换根属性 `data-theme`，不引入重型 UI 组件库 |
| 图标库 | `lucide-vue-next` | **唯一允许的图标来源**，统一细线风格（`stroke-width: 1.5`～`1.75`） |
| Tauri JS API | `@tauri-apps/api` v2 + 对应官方插件 JS 包 | 仅通过 `src/api/` 封装层调用，组件内禁止散落裸 `invoke()` |

### 2.2 Rust 后端核心 Crates（`src-tauri/Cargo.toml`）
| Crate | 关键特性 / 用途 |
| --- | --- |
| `tauri` (v2) | 跨平台核心运行时（通用启用 `image-png`；仅 Windows 目标启用 `tray-icon`） |
| `tauri-build` (v2) | 构建脚本 |
| `tauri-plugin-dialog` (v2) | 原生文件选择（导入 `.txt`/`.epub`）、规则导出保存对话框（跨平台） |
| `tauri-plugin-single-instance` (v2) | **仅 Windows**：单实例锁，拦截二次启动参数并唤醒主窗口 |
| `tauri-plugin-global-shortcut` (v2) | **仅 Windows**：全局快捷键（老板键快速隐藏/显示主窗口） |
| `tauri-plugin-updater` (v2) | **仅 Windows**：基于免代理镜像 `latest-mirror.json`（优先）与 GitHub Releases `latest.json`（自动回退）及 Ed25519 签名的应用内自动检查、下载与更新 |
| `rusqlite` | **必须启用 `bundled` 特性**，内置 SQLite 源码编译，零外部 DLL/系统库依赖 |
| `chardetng` | 无 BOM 中文/多语种字节流编码探测 |
| `encoding_rs` | 流式转码（UTF-8 / GBK / GB18030 / UTF-16LE / UTF-16BE → UTF-8） |
| `regex` | 中文章节识别、广告净化正则编译与匹配、可选正则全文检索 |
| `zip` | 读取 EPUB 归档容器与按需提取 XHTML / 插图字节流（禁用不必要的加密/压缩特性保持轻量） |
| `image` (0.25) | 仅启用 `png` / `jpeg` / `webp` 轻量纯 Rust 特性（`default-features = false`），用于用户自定义书籍封面格式校验、Lanczos3 等比缩放至宽 `360px` 与编码落盘 |
| `roxmltree` | 零拷贝、轻量稳定的 XML 解析（`container.xml`、`.opf`、`.ncx`、XHTML） |
| `hanconv` (0.6) | 繁简互转（`t2s` / `s2t`），在输出章节标题与正文文本时按需实时转换（0.3.x 已 yank，锁定 0.6 系列） |
| `serde` / `serde_json` | IPC DTO、配置表 JSON 序列化与反序列化 |
| `thiserror` | 统一后端错误类型定义，映射为结构化 `CommandError` |
| `sha2` | 计算导入文件 SHA-256 哈希，用于去重、生成稳定 `book_id` 及非 Windows 沙盒密钥认证流加密 |
| `percent-encoding` | EPUB 内部 href、自定义协议 URL 与 Provider 下载路径段编解码 |
| `reqwest` (0.13) | 禁用 `default-features`（零 OpenSSL / `native-tls`），启用 `json` / `rustls-no-provider` / `stream`，统一复用纯 Rust `rustls` + `ring` TLS 栈 |
| `tokio-rustls` (0.26) / `rustls-native-certs` (0.8) / `rustls-platform-verifier` (0.7) | 复用 `ring` 加密后端提供轻量 RFC 6455 WSS 客户端支持微软在线自然语音 v2 协议；Windows 使用 `rustls-native-certs`，非 Windows（含 iOS）使用 `rustls-platform-verifier` 对接系统根证书信任链 |
| `base64` (0.23) / `url` (2) / `getrandom` (0.3) | 直接复用 `Cargo.lock` 既有依赖，用于 OPDS HTTP Basic Auth、URL 相对解析、封面/音频 Base64 编码与 WebSocket / 沙盒加密随机数 |
| `futures-util` (0.3) | 流式读取外部下载器成品文件、OPDS 电子书与合成音频响应体 |
| `notify` (8) | **仅 Windows**：原生 `ReadDirectoryChangesW` 非递归目录监听（Watch Folder） |
| `windows-sys` | **仅 Windows**：最小 Win32 API 特性（字体枚举、整窗透明度、DPAPI 凭据加密、托管子进程 Job Object、WinINET 系统代理读取、本地日期） |

### 2.3 窗口与安全配置（`src-tauri/tauri.conf.json` 要点）
- 主窗口 `label` 固定为 `"main"`，初始配置：`decorations: false`（自定义极简无边框标题栏）、`shadow: true`（保留 Windows 原生边缘微阴影与窗口吸附）、`resizable: true`、`width: 1120`、`height: 760`、`minWidth: 680`、`minHeight: 480`、`visible: false`（待首帧主题 CSS 与窗口尺寸应用完毕后再由前端/启动钩子显示，避免启动白屏闪烁）。
- **透明度实现说明**：Tauri 2 核心窗口能力 schema **不提供**内置 `core:window:allow-set-opacity` 权限。整窗不透明度调节（范围 `0.35`～`1.0`）统一由后端自定义 Command `set_window_opacity` 实现：当 `opacity < 0.999` 时为窗口附加 Win32 `WS_EX_LAYERED` 样式位并调用 `SetLayeredWindowAttributes`；当 `opacity >= 0.999` 时**移除 `WS_EX_LAYERED` 样式位**并通知窗口刷新，避免 100% 不透明状态下 DWM 仍有分层合成开销，同时无需启用 `transparent: true`，完整保留 Windows 10/11 原生窗口阴影与 Aero Snap 性能。
- **安装包目标、文件关联与更新产物**：`bundle.targets` 锁定为 `["nsis"]`，仅生成 Windows `.exe` 安装包，在 `bundle.fileAssociations` 配置 `.epub`（`application/epub+zip`）与 `.txt`（`text/plain`）系统文件关联，并开启 `bundle.createUpdaterArtifacts: true` 输出签名校验文件；`plugins.updater.endpoints` 顺序配置双端点（优先 `https://gh-proxy.com/https://github.com/sqdhtdw/QuietRead/releases/latest/download/latest-mirror.json`，失败自动回退官方 `latest.json`；工作流支持通过仓库变量 `vars.UPDATER_MIRROR_PREFIX` 替换镜像前缀），配置 Ed25519 公钥（私钥严禁入库）且 `windows.installMode` 设为 `"passive"`。工作流固定提取 Tag 附注传给 `releaseBody` 并关闭 `generateReleaseNotes`，前端 `UpdateDialog.vue` 剥离 Markdown 标记后纯文本插值渲染。
- **文件系统隔离**：前端不引入 `tauri-plugin-fs`，所有文件读写、备份导入导出均由 Rust 后端受控完成；定位源文件 `reveal_book_in_explorer` 直接由 Rust 调用 `explorer.exe /select,<path>` 实现。
- **CSP 策略与自定义协议源**：严格限制 `default-src 'self'`，允许 `img-src 'self' data: quietread: http://quietread.localhost https://quietread.localhost`、`media-src 'self' blob: data:`（供多引擎 TTS 合成音频 `Blob` URL 播放）与 `style-src 'self' 'unsafe-inline'`（仅用于动态排版 CSS 变量），禁止 `unsafe-eval` 与任何远程外链资源加载。后端 `protocol::QUIETREAD_PROTOCOL_ORIGIN` 按目标平台自动区分 WebView2（`http://quietread.localhost`）与 Apple WKWebView（`quietread://localhost`）。
- **跨平台条件编译与 iOS 云端构建边界**：
  - `src-tauri/capabilities/` 拆分为通用 `default.json`（`core:default`、`core:event:default`、`dialog:allow-*`）与桌面专属 `desktop.json`（`platforms: ["windows", "linux", "macOS"]`，承载窗口控制、全局老板键与自动更新权限）；
  - Windows 桌面专属模块（DPAPI、`opacity.rs`、`mini_window.rs`、`tray.rs`、`shortcut.rs`、`watcher.rs` 实时监听、`single_instance.rs`、`tomato.rs` 本地托管子进程与 `explorer.exe` 打开目录）均采用 `#[cfg(target_os = "windows")]` 隔离，非 Windows 平台提供同签名跨平台实现或安全 No-op 桩函数，保证 `lib.rs` 注册的全部 Commands 均可正常编译调用；
  - 凭据静态加密在非 Windows（含 iOS）采用应用沙盒独立随机密钥文件（`{data_dir}/.quietread-sandbox.key`，Unix `0o600` 权限，已列入缓存清理受保护文件名白名单且不随备份导出）+ 纯 Rust `SHA-256` 流加密与 `HMAC-SHA256` 认证（`sandbox_hex:` 前缀），使 WebDAV、AI、OPDS 与自定义 TTS 密钥可在 iPhone 沙盒持久化；
  - iOS 系统「打开方式」通过 `src-tauri/Info.ios.plist` 声明 `.epub` / `.txt` 文档类型、`LSSupportsOpeningDocumentsInPlace = false`（确保系统自动拷贝至应用沙盒 `Documents/Inbox/` 避免安全作用域受限）、`CADisableMinimumFrameDurationOnPhone = true`（解锁 iPhone ProMotion 120Hz 高刷新率滚动与动画）及 `UIBackgroundModes = ["audio"]` 后台音频播放能力，并在 `lib.rs` 监听 `#[cfg(target_os = "ios")] RunEvent::Opened { urls }`，将 `file://` URL 提取为本地路径写入 `pending_open_files` 并派发 `app://open-files`；同时通过 `src-tauri/tauri.ios.conf.json` 显式覆盖主窗口 `visible: true`（Tauri v2 自动按 RFC 7396 合并），防止 Windows 防白屏用的 `visible: false` 影响 iOS 首屏显示；
  - 前端 `index.html` 声明 `viewport-fit=cover` 与动态 `<meta name="theme-color">`，全局 `tokens.css` / `base.css` 与 `settingsStore` 实时同步四套主题下的根背景色、`theme-color`、`color-scheme` 与 `--safe-*` 安全区，禁用整页 `overscroll-behavior` 回弹、抽屉/弹窗强制 `overscroll-behavior: contain`、非正文 UI 禁用 `-webkit-touch-callout`（保留 `.reader-article` 原生划词）并在 `< 640px` 强制表单输入字号 `16px` 防止 iOS 聚焦放大；通过 `src/utils/platform.ts` 在 iOS 端自动隐藏 Windows 窗口控制按钮、摸鱼小窗/置顶按钮并跳过桌面自动更新器与桌面拖放监听；`scroll` 模式补充移动端触控二次上拉/下拉边缘切章（`<= 2px` 容差、兼容短章与防单次滑底误触、下拉回上一章对齐底部后显影防闪头），`ReaderView` 监听 `visibilitychange(hidden)` 与 `pagehide` 同步采样并跳过防抖即时落盘阅读锚点；`< 640px` 书架顶栏采用双行布局（首行汉堡侧边栏菜单 + 标题 + 不折行搜书/导入按钮，次行全宽搜索框），筛选栏支持横向平滑滚动不裁切，设置弹窗自动转为全屏单列 + 顶部横向分类胶囊；
  - **120Hz 左右仿真翻页与手势引擎（`pageTurnMode`）**：`app_settings` 新增 `pageTurnMode`（`scroll` 上下滚动 / `slide` 左右平移 / `curl` 左右仿真，iOS 端默认 `curl` + 单栏分页，桌面端默认 `scroll`，老库缺省按既有 `readingMode` 平滑回退）。分页舞台采用全屏贯通纸面配合隐藏安全区探针读取 `--safe-*` 像素，严格按 `Math.floor` 整数像素对齐 `column-width` / `pageStride` / `stageLeftInset` / `translate3d`，配合段落索引与首字符偏移双锚点保位防重排跳变；分页态提供三段式点击热区（左 `30%` 上一页 / 中 `40%` 切换顶底栏 / 右 `30%` 下一页）与触摸跟手拖拽（`10px` 死区保护长按划词，最左侧 `18px` 边缘拖动留给 iOS 系统返回手势且不影响左侧点击热区，桌面宽屏 `>= 640px` 禁用鼠标左键拖拽保留原生划词；支持途中反向快拉取消，位移超 `25%` 或轻扫速度达标则以 `260ms`～`300ms` `cubic-bezier(0.22, 1, 0.36, 1)` 补全翻页，快翻连点支持打断并快速落定上一页后衔接下一页；全书首末章边界施加非线性橡皮筋阻力直接位移回弹而不进入空白翻页层）；`curl` 模式彻底废弃 `rotateY` 透视旋转与中途淡出，采用纯 `overflow: hidden` + `translate3d` + `opacity` **三层折痕卷页模型**（静止底层目标页 + 右侧 `44px` 软阴影、表层盖页外裁切 `c - W` 与内反位移 `W - c` 锁死文字坐标 `0px`、折痕纸背卷边层 `FlapA`/`FlapB` + 自由边 `24px` 暗影 + 独立外层镜像壳 `translate3d(W,0,0) scaleX(-1)` 透出低不透明度哑光纸背字影 + 折痕圆柱明暗过渡，完美适配素白/羊皮/护眼/墨夜 4 套主题），并持久化缓存正面与纸背章节克隆层（仅在章节/排版/视口/主题/插图解码变更时重建、翻页起手仅同步页码位移，且仅在翻页期挂 GPU `will-change`），跨章回翻上一章末页全程以同主题纸面遮挡至末页对齐后显影，全面联动 TTS 听书跨页自动翻页与自动阅读定时翻页；
  - 云端构建由 `.github/workflows/ios-build.yml`（`macos-latest`，支持 `workflow_dispatch` 与 `v*` 标签并行触发）执行：`yarn tauri ios init --ci` → Python `plistlib` 合并 `src-tauri/Info.ios.plist` → `yarn tauri ios build --target aarch64 --no-sign --ci`（含 `xcodebuild archive` 免签名归档兜底）→ `lipo -archs` 校验真机 `arm64` 切片 → 打包 `QuietRead_<version>_ios-unsigned.ipa` 并上传 Artifact / 附加至 Release 资产（供免费 Apple ID 通过 Sideloadly / SideStore 侧载安装）；`src-tauri/gen/` 已在 `.gitignore` 中忽略。

### 2.4 权限配置（`src-tauri/capabilities/default.json` & `desktop.json`）
按最小权限原则仅绑定到 `"main"` 窗口：

```json
// default.json（跨平台通用）
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "QuietRead 跨平台通用权限集合（最小权限原则）",
  "windows": ["main"],
  "permissions": [
    "core:default",
    "core:event:default",
    "dialog:allow-open",
    "dialog:allow-save",
    "dialog:allow-message",
    "dialog:allow-confirm"
  ]
}
```

桌面端窗口控制（`core:window:allow-*`）、全局快捷键（`global-shortcut:allow-*`）与自动更新（`updater:default`）独立配置于 `src-tauri/capabilities/desktop.json`（限定 `"platforms": ["windows", "linux", "macOS"]`），避免 iOS 交叉编译期触发桌面插件权限校验失败。

> 注：前端不直接操作本地文件系统，因此不配置 `tauri-plugin-fs` 与 `fs:allow-*` 权限；全局快捷键虽在 capabilities 声明对应插件权限，但业务层**统一通过 Rust Command `set_boss_key` 执行解析、冲突检测、注销旧键、注册新键与落库**。

---

## 3. Rust 后端核心引擎设计

### 3.1 应用数据目录布局
位于 `app.path().app_data_dir()`（Windows 下通常为 `%APPDATA%\com.quietread.app\`）：

```text
com.quietread.app/
├── quietread.db                  # SQLite 主数据库
├── quietread.db-wal              # WAL 日志（运行时生成）
├── quietread.db-shm              # WAL 共享内存索引（运行时生成）
├── .quietread-sandbox.key        # 仅非 Windows / iOS：应用沙盒随机主密钥（0o600，受清理白名单保护且不导出）
├── cache/
│   ├── txt/
│   │   └── {book_id}.utf8.txt    # 规范化清洗后的 UTF-8 纯文本缓存
│   └── epub/
│       └── {book_id}.epub        # 导入时复制的只读受控 EPUB 副本（防原文件移动/删除）
└── covers/
    └── {book_id}.{ext}           # 提取的 EPUB 封面图（jpg/png/webp/gif）
```

- `book_id`：取文件 SHA-256 十六进制前 24 位（全小写 `[0-9a-f]{24}`），既满足 URL / 文件名安全，又天然杜绝路径穿越。
- 文件写入规范：所有缓存与封面均先写入 `*.tmp` 临时文件，`flush` / `sync_all` 后通过 `std::fs::rename` 原子替换目标文件；删除书籍时同步清理对应数据库记录（外键级联）、缓存文件与封面文件。

### 3.2 TXT UTF-8 规范化缓存引擎
1. **防重与元数据初提取**：
   - 流式计算源文件 SHA-256（256 KB 分块）与字节大小；若 `books.file_hash` 已存在，返回 `already_exists = true` 与既有 `book_id`，不重复写入。
   - 默认书名取去扩展名后的文件名；若符合常见 `《书名》作者：XXX` 或 `书名 - 作者` 格式，尝试温和拆分书名与作者（无法确认时作者留空）。
2. **编码探测（BOM 优先 → 严格 UTF-8 → `chardetng`）**：
   - 读取文件头与采样缓冲区（最多 128 KB）。
   - BOM 精确识别：`EF BB BF` → `UTF-8`；`FF FE` → `UTF-16LE`；`FE FF` → `UTF-16BE`。
   - 无 BOM 时，若采样段（剔除尾部可能被采样截断的最多 3 个不完整 UTF-8 尾字节）通过 `std::str::from_utf8`，优先判定为 `UTF-8`（若后续流式解码遇到非法 UTF-8 字节序列，则自动回退到 `chardetng` 重新从头流式解码，防止文件前部全 ASCII、后部为 GBK 的误判）。
   - 否则使用 `chardetng::EncodingDetector::guess(None, true)`；当结果为 `GBK` 时统一提升为 `encoding_rs::GB18030`（向后完全兼容 GB2312/GBK 且覆盖生僻字）。
   - 记录最终识别编码至 `books.source_encoding`。
3. **流式转码与基础文本清洗**：
   - 使用 `encoding_rs::Decoder::decode_to_string` 按 256 KB 块流式解码，按行拼接输出到 `BufWriter`，处理 50 MB～200 MB 大文件时内存保持常数级低水位。
   - 行级规范化处理：
     - 统一 `\r\n` / `\r` 为 `\n`。
     - 去除 BOM（`\u{FEFF}`）、零宽空白（`\u{200B}`、`\u{200C}`、`\u{200D}`、`\u{2060}`）与除 `\n`、`\t` 外的 ASCII 控制字符。
     - 裁剪每行行首与行尾空白字符（含全角空格 `\u{3000}`）；首行缩进完全交由前端 CSS `text-indent` 渲染。
     - 过滤空白行，段落之间在缓存中统一以**单个 `\n`** 分隔，段落间距完全交由前端 CSS `margin-bottom` 控制。
     - 可选断行修复（`fixLineBreaks`，默认关闭）：当开启时，针对早期按固定列宽硬换行的 TXT，若非标题行的行尾未以常见句末/闭合标点（`。！？…”’」』】》!?;:`）结尾且下一行非章节标题，自动合并为同一连续段落。
     - 按 `priority ASC` 顺序应用所有已启用的全局净化规则（`purify_rules` 中 `scope = 'global'` 且 `is_enabled = 1`；重清洗时一并应用该书 `scope = 'book'` 的规则）；若整行被净化为空串则直接跳过。
4. **重建缓存与重清洗策略**：
   - 当用户修改净化规则或自定义分章正则并触发单书重解析（`reparse_book` / `apply_purify_rules_to_book`）时：
     - 若原 `source_path` 仍存在且哈希未变，从源文件重新执行转码、清洗与分章索引（允许关闭旧规则后恢复内容）。
     - 若原 `source_path` 不可访问，则对现有 `{book_id}.utf8.txt` 增量执行当前启用规则与分章重索引，并在返回值中向前端提示“源文件已不存在，基于现有缓存重建”。
   - 重建索引后尽力按原章节标题或 `read_percent` 映射修复 `reading_progress.chapter_index`，避免进度归零。

### 3.3 字节偏移按章索引引擎（严禁整本传前端）
1. **逐行扫描**：
   - 使用 `BufReader` 逐行读取已落盘的 `{book_id}.utf8.txt`（`read_line` 累加 `line.len() as i64`）。因每行由合法 UTF-8 组成且以 `\n` 结尾，记录的 `(byte_start, byte_end)` **必然精确对齐 UTF-8 字符边界**。
2. **章节识别规则**：
   - 标题行前置过滤：去除空白后 Unicode 字符数须满足 `1 <= chars <= 50`，排除以常见句末/对话标点开头或明显过长的正文行。
   - 默认正则集合（优先级从高到低，若书籍设置了 `chapter_rule_override` 则优先使用用户正则）：
     - 主章节：`^(第[零一二三四五六七八九十百千万两〇0-9]{1,9}[章回节卷部集篇幕])(?:[\s：:·、.\-—_]+.*)?$`
     - 常见序跋/番外：`^(楔子|序|序言|序章|前言|引子|引言|内容简介|后记|尾声|终章|大结局|完本感言)(?:[\s：:·、.\-—_]+.*)?$`
     - 番外与话数：`^(番外|外传|特别篇)(?:[\s：:·、.\-—_]+.*)?$`、`^(第[0-9]{1,6}话)(?:[\s：:·、.\-—_]+.*)?$`
     - 英文卷章：`(?i)^(chapter|prologue|epilogue)\s+[0-9ivxlcdm]+(?:[\s：:.\-—_]+.*)?$`
   - 序言归集：若首条匹配章节 `byte_start > 0`，将 `0..first_byte_start` 归为 `chapter_index = 0`，标题为 `"前言"`。
   - **无章节标题兜底分段**：若全文未匹配到任何章节，按固定阈值 **3,000 个 Unicode 字符** 进行分段，始终在段落换行符 `\n` 处截断（仅当单行无换行且超过 12,000 字节的极端畸形文件时，才通过 `str::floor_char_boundary` 在合法字符边界切分），生成 `第 1 节`、`第 2 节`……。
   - 同步累加每章 `char_count`（非空白字符数）与全书 `total_chars`。
   - 所有章节在**单个 SQLite 事务**内批量写入 `chapters` 表。
3. **按章切片读取**：
   - `get_chapter_content(book_id, chapter_index)` 仅查询目标章节的 `(byte_start, byte_end)`，断言 `0 <= byte_start <= byte_end <= file_len`，通过 `File::seek` + `Read::take` 读取单章字节切片，调用 `String::from_utf8`（异常时返回结构化 `CACHE_CORRUPTED` 错误而非 `panic`）。
   - TXT 返回结构为按 `\n` 切分后的 `paragraphs: Vec<String>`（或单章规范文本，规格定义见第 6 节；使用 `paragraphs` 可免去前端二次大字符串正则拆分，直接渲染 `<p>` 列表）。
   - 若生效繁简模式为 `t2s` 或 `s2t`，仅在 Rust 输出 DTO 前调用 `hanconv::traditional_to_simplified` / `hanconv::simplified_to_traditional` 实时转换章节标题与段落，绝不篡改缓存文件。

### 3.4 EPUB 图文解析与安全协议
1. **结构解析（`zip` + `roxmltree`）**：
   - 导入时将原 `.epub` 复制至 `cache/epub/{book_id}.epub`，验证可正常作为 ZIP 打开。
   - 解析 `META-INF/container.xml`，获取 `<rootfile full-path="..."/>` 指向的 OPF 文件路径并提取基准目录 `opf_dir`。
   - 解析 OPF：
     - `metadata`：提取 `title`、`creator`、`description`；查找封面（优先 EPUB 3 `item[properties~="cover-image"]`，回退 EPUB 2 `meta[name="cover"]` 对应的 `manifest` 项），提取落盘至 `covers/{book_id}.{ext}`。
     - `manifest`：映射 `id → { resolved_href, media_type, properties }`，所有相对路径均经 percent-decode 与 POSIX 路径段归一化（消除 `.` 与 `..`，越出归档根目录的路径一律拒绝）。
     - `spine`：遍历 `itemref` 构建线性阅读章节序号 `chapter_index`（从 0 开始）。
   - 目录（TOC）解析：
     - 优先解析 EPUB 3 `nav` 文档中 `epub:type="toc"` 的嵌套 `<ol>/<li>/<a>`，记录目录标题、归一化 `href`、锚点 `fragment` 与层级 `level`（从 0 起算）。
     - 回退解析 EPUB 2 NCX 文档的嵌套 `<navMap>/<navPoint>`。
     - 与 `spine` 对齐合并：支持一个 XHTML 对应多个带 `fragment` 锚点的目录项；对于未出现在 TOC 中的 `spine` 文件，若含有效正文或插图则补入目录（标题回退 XHTML `<title>` 或 `第 N 章`）。
2. **XHTML 正文净化与样式剥离**：
   - 使用 `roxmltree` 解析章节 XHTML 前执行两项轻量容错预处理，兼容国内老旧转换版 EPUB：
     - **空标签自闭合归一化**：将未闭合的 `<br>`、`<hr>`、`<img>`（含带属性但缺少结尾 `/` 的大小写变体，如 `<br class="x">`、`<img src="a.jpg">`）自动补全为 `<br />`、`<hr />`、`<img ... />`。
     - **常见 HTML 命名实体数值化**：将 `&nbsp;`、`&mdash;`、`&ndash;`、`&hellip;`、`&ldquo;`、`&rdquo;`、`&lsquo;`、`&rsquo;`、`&middot;`、`&copy;` 等常见命名实体转换为 XML 数字字符引用，避免严格 XML 解析失败。
   - 仅遍历 `<body>` 子树并重建干净的 HTML 片段：
     - **标签白名单**：`p`, `div`, `section`, `article`, `h1`, `h2`, `h3`, `h4`, `h5`, `h6`, `blockquote`, `pre`, `code`, `br`, `hr`, `em`, `i`, `strong`, `b`, `u`, `s`, `sup`, `sub`, `span`, `a`, `ul`, `ol`, `li`, `figure`, `figcaption`, `img`, `table`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`, `ruby`, `rt`, `rp`；SVG 封面/全页插图节点（`<svg>` 内的 `<image>`）统一降级提取为标准 `<img src="..." alt="" />`。
     - **黑名单整树丢弃**：`script`, `style`, `link`, `meta`, `iframe`, `frame`, `object`, `embed`, `applet`, `form`, `input`, `button`, `audio`, `video`。
     - **属性白名单与原书样式剥离**：彻底移除 `style`、`class`、`bgcolor`、`color`、`face`、`size`、`width`、`height`、`align` 及全部 `on*` 事件属性，确保阅读器字号、字体、行距与纸张背景 100% 接管视觉。仅保留：
       - 所有元素可选安全 `id`（用于章节 `fragment` 锚点定位，前缀规范化为 `qr-anchor-{sanitized}` 避免与宿主页面 DOM ID 冲突）。
       - `img`：`src`（重写为自定义协议 URL）、`alt`（HTML 转义）、追加固定 `loading="lazy" decoding="async"`。
       - `a`：仅保留书内锚点/章节引用（转为 `data-epub-href` 属性由前端安全拦截跳转），过滤外链执行与 `javascript:`/`data:` URL。
       - `td` / `th`：仅保留合法数字 `colspan`、`rowspan`。
     - **文本节点处理**：广告净化正则与 `hanconv` 繁简转换**严格仅作用于文本节点**，随后进行标准 HTML 实体转义输出，避免误伤 HTML 结构或引入 XSS。
3. **自定义安全协议 `quietread`**：
   - 在 Rust 端通过 `Builder::register_uri_scheme_protocol("quietread", ...)` 注册。
   - Windows WebView2 访问路由（后端返回给前端的统一格式为 `http://quietread.localhost/...`）：
     - 插图资源：`GET http://quietread.localhost/epub/{book_id}/{encoded_inner_path}`
     - 书籍封面：`GET http://quietread.localhost/cover/{book_id}`
   - 安全校验红线：
     - 严格校验 `book_id` 仅匹配 `^[0-9a-f]{24}$`。
     - 对 `encoded_inner_path` 解码并归一化，拒绝包含 `..`、`\`、空字节 `\0` 或以 `/` 开头的路径。
     - 仅放行图片 MIME 白名单：`image/jpeg`、`image/png`、`image/gif`、`image/webp`、`image/avif`、`image/svg+xml`；其余类型直接返回 `403 Forbidden`。
     - 统一附带安全响应头：`X-Content-Type-Options: nosniff`、`Cache-Control: private, max-age=3600`；针对 `image/svg+xml` 额外附带 `Content-Security-Policy: default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'`，彻底阻断 SVG 内嵌脚本。

### 3.5 SQLite 并发安全与迁移机制
- 每个新建连接统一执行初始化 PRAGMA：
  ```sql
  PRAGMA journal_mode = WAL;
  PRAGMA synchronous = NORMAL;
  PRAGMA busy_timeout = 5000;
  PRAGMA foreign_keys = ON;
  PRAGMA temp_store = MEMORY;
  ```
- 连接封装（`DbManager`）：
  - `db_path: PathBuf`
  - `write_conn: Mutex<Connection>`：所有写操作（导入入库、进度保存、书签/标签/净化规则/配置变更）通过 `with_write` / `with_transaction` 串行化，彻底消除多线程写锁冲突。
  - 轻量只读查询通过独立 `read_conn: Mutex<Connection>`（`SQLITE_OPEN_READ_ONLY`）执行；耗时后台任务（全文检索、后台重解析）在 `tokio::task::spawn_blocking` 内按需打开短期只读连接，充分利用 WAL 模式实现**读写并发互不阻塞**。
- Schema 迁移：基于 `PRAGMA user_version` 在应用启动与备份恢复时于事务内顺序执行增量迁移（当前目标版本 `user_version = 7`：`v2` 为 `books` 表幂等新增 `external_source_key TEXT` 列及非空部分唯一索引 `idx_books_external_source_key`；`v3` 幂等新增 `book_highlights` 表及 `(book_id, chapter_index)` 索引、`daily_reading_stats` 表；`v4` 幂等新增 `book_ai_messages` 表；`v5` 幂等新增 `sync_tombstones` 删除墓碑表，并为 `bookmarks` 增补 `sync_id`/`updated_at`、为 `purify_rules` 增补 `sync_id` 以防跨设备自增主键冲突；`v6` 为 `books` 表幂等新增 `group_name` / `group_updated_at` 及索引 `idx_books_group_name` 支持自定义书架分组与 WebDAV 时间戳防复活同步；`v7` 幂等新增独立阶段提要与角色卡片表 `book_ai_recaps` 并通过外键 `ON DELETE CASCADE` 随删书级联清理；并保持 `REQUIRED_TABLES` 为核心 8 表以兼容旧备份导入自动升级），并幂等写入内置默认净化规则与默认配置。

### 3.6 系统集成设计
- **单实例、文件关联打开与目录拖拽展开**：
  - `tauri-plugin-single-instance` 作为首个插件注册，并在 `tauri.conf.json` 的 `bundle.fileAssociations` 注册 `.epub` 与 `.txt` 系统关联。
  - 冷启动（`std::env::args_os().skip(1)`）与二次启动回调（透传进程 `cwd`）均复用 `extract_book_paths_with_cwd`：支持相对路径解析、引号剥离与 `file://` URI 转换，筛选存在且后缀为 `.txt` / `.epub`（大小写不敏感）的常规文件路径并去重。
  - 冷启动路径暂存于受 `Mutex<Vec<String>>` 保护的 `AppState.pending_open_files`，前端挂载后主动消费 `get_pending_open_files()`；二次启动时唤醒聚焦主窗口（`show` → `unminimize` → `set_focus`），压入队列并向 `"main"` 派发 `app://open-files`，前端统一串行消费队列，自动导入或匹配已有书籍记录并直接切换至阅读视图打开。
  - 窗口内原生拖拽（`getCurrentWebview().onDragDropEvent`）支持 `.epub`、`.txt` 及文件夹：拖拽悬停展示苹果风大圆角毛玻璃虚线投放提示框（透明/摸鱼窗口下自动回退纯色）；`import_books` 调用 `engine::expand_import_paths` 自动展开目录（最多递归 5 层子目录，跳过符号链接并去重）批量入库并刷新书架；单本拖入时保持当前视图不强制跳转，弹出附带「立即阅读」操作按钮的毛玻璃 Toast。
- **孤立封面与冗余缓存安全清理**：
  - `scan_redundant_cache` / `clean_redundant_cache` 仅扫描 `{app_data_dir}/covers/`（比对 `books.cover_path`）、`{app_data_dir}/cache/` 与 `{app_data_dir}/books/`（比对 `books.cache_path`）下未被数据库引用的常规文件，以及残留的 `pre-sync-backup.db.tmp`。
  - 严格安全守卫：跳过修改时间距今不足 `60` 秒的文件，跳过符号链接并校验 `canonicalize()` 边界；严禁触碰 `quietread.db*`、`pre-sync-backup.db`、`webdav-sync-cache.json`、`fonts/`、`logs/`、`tomato-bridge/` 及任何 `books.source_path` 外部源文件；清理时仅删除目标文件，完整保留 `cache/`、`covers/`、`books/` 等目录结构。设置页「关于与更新」提供扫描明细、确认清理与存储占用自动刷新。
- **Windows 系统字体枚举**：
  - 在 `spawn_blocking` 中调用 Win32 `GetDC(0)` + `EnumFontFamiliesExW`（`lfCharSet = DEFAULT_CHARSET`）遍历字体家族名 `lfFaceName`，完成后释放 DC。
  - 过滤空名与 `@` 开头的竖排字体，利用 `BTreeSet` 去重；响应中标记推荐阅读字体（从本机**实际存在**的 `LXGW WenKai` / `霞鹜文楷`、`Source Han Serif SC` / `思源宋体`、`Source Han Sans SC` / `思源黑体`、`FangSong` / `仿宋`、`KaiTi` / `楷体`、`SimSun` / `宋体`、`Microsoft YaHei` / `微软雅黑` 等中识别）供前端置顶分组展示。
- **系统托盘（Tray）**：
  - 左键单击/双击托盘图标：切换显示并聚焦主窗口。
  - 右键托盘菜单：`显示 / 隐藏`、`置顶窗口`（同步发出 `app://tray-toggle-pin` 保持前端顶栏图标状态一致）、分隔线、`退出`。
  - 拦截主窗口 `CloseRequested` 事件：当设置 `closeBehavior == "tray"` 时调用 `api.prevent_close()` 并 `window.hide()`；为 `"exit"`（默认）时正常退出并确保托盘清理与数据库连接释放。
- **全局老板键（Boss Key）**：
  - 默认未启用（避免未经提示抢占用户其他软件全局热键），提供常用预设（如 `Alt+Q`、`Ctrl+Shift+H`）与自定义录入。
  - 触发时：若主窗口当前可见且未最小化则 `hide()`；否则 `show()` → `unminimize()` → `set_focus()`。
  - 注册失败（被系统或其他进程占用）时返回明确错误码 `SHORTCUT_CONFLICT`，不覆写旧的有效配置。
- **数据备份与恢复**：
  - `export_backup(dest_path)`：在持写锁期间先执行 `PRAGMA wal_checkpoint(TRUNCATE)` 将 WAL 刷回并截断，确保主库文件独立完整，再通过临时文件 + 原子重命名复制至目标路径（涵盖书架、标签、章节索引、进度、书签、净化规则与全部设置；不含体积庞大的本地书籍缓存副本，导入恢复后若缓存缺失可提示用户重新关联导入或基于同路径重解析）。
  - `import_backup(src_path)`：先校验魔数（`SQLite format 3\0`）、以只读模式执行 `PRAGMA quick_check` 并确认 8 张核心表结构齐全；随后将当前库临时备份为 `quietread.db.bak`，安全替换主库并清除残留 `-wal`/`-shm`，重新建立 WAL 连接并运行迁移校验，任一步失败自动从 `.bak` 回滚。
- **全文关键词检索**：
  - 在 `tokio::task::spawn_blocking` 中执行，每次发起新检索前先将 `AppState.search_cancel: Arc<AtomicBool>` 旧令牌置为 `true` 并替换为新令牌，支持快速切换关键词或关闭面板时立即中止。
  - `limit` 参数后端硬限制为 `1..=200`（默认 `200`），命中条数达到 `200` 立即早停并返回 `truncated: true`。
  - 支持普通子串匹配（默认忽略 ASCII 大小写）与可选正则匹配（非法正则返回 `INVALID_REGEX`）。
  - TXT 按 `chapters` 顺序流式读取缓存切片匹配；EPUB 按 `spine` 顺序提取纯文本节点匹配。
  - 每条命中记录基于 `char_indices()` 向前后各安全截取约 30 个 Unicode 字符（去除换行压缩为空格）作为 `snippet`，并附上关键词在 `snippet` 内的 **Unicode 标量值（`char` / code point）起止索引** `(highlight_start, highlight_end)`；前端必须统一使用 `Array.from(snippet).slice(highlightStart, highlightEnd)` 切分并以纯文本节点渲染 `<mark>`，既避免 UTF-16 代理对偏移错位，也严禁使用 `v-html` 拼接关键词防 XSS。
- **应用内自动更新（GitHub Releases）**：
  - 首屏显示完成约 1.5 秒后在后台静默检查更新（超时 10 秒）；离线、超时或暂无可用 Release 时静默忽略，不打扰阅读。
  - 若远端版本高于当前版本且不等于 `app_settings.ignoredUpdateVersion`，弹出圆润简洁的更新提示弹窗 `UpdateDialog.vue`（纯文本展示更新说明，遵循苹果风柔和视觉规范，零 Emoji）；用户可选择「立即更新」（清空 `ignoredUpdateVersion`、展示实时下载进度与百分比、下载期锁定关闭，安装完成后调用 `restart_app` 兜底重启）、「跳过此版本」（写入 `ignoredUpdateVersion` 持久化）或「稍后再说」（仅关闭本次弹窗）。
  - 系统设置弹窗「关于与更新」区域支持手动检查更新，无视 `ignoredUpdateVersion` 限制；已是最新版本或网络异常时在行内给出温和提示。
- **连载同书覆盖追更、监听目录与可插拔 `BookProvider` 桥接**：
  - `import_or_update_book` 支持按 `external_source_key`（优先）或原文件路径（监听目录场景，大小写不敏感）匹配既有书籍：哈希一致返回 `up_to_date`；哈希变化时先在临时缓存完成转码/校验再原子替换（支持 `epub` ↔ `txt` 跨格式覆盖与失败回滚），保持 `book_id` 主键不变并复用章节替换与进度重映射逻辑，完整保留阅读进度、书签、标签、置顶状态、自定义元信息、排版/繁简/分章覆盖规则及既有封面。
  - **监听文件夹（Watch Folder）**：由 `WatchFolderManager` 非递归监听用户选定目录顶层 `.txt`/`.epub` 文件的新增与修改，忽略 `.crdownload` / `.part` / `.tmp` 等临时下载后缀与隐藏文件，经 `1200ms` 防抖及两次大小/`mtime`/可读性稳定采样后自动入库或覆盖追更；支持配置变更/备份恢复后热启停及 `scan_watch_folder` 手动扫描。
  - **可插拔 `BookProvider`（首批 `TomatoProvider`）**：严禁捆绑第三方二进制。支持 `managed`（按需绑定 `127.0.0.1:<空闲端口>`，以 `--server --data-dir <app_data>/tomato-bridge` 与同目录 `current_dir` 无黑框 `CREATE_NO_WINDOW` 启动，绑定 Win32 Job Object `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 杜绝崩溃/强杀残留，复用前通过 `try_wait()` 检测存活并在意外退出时清理旧句柄/Job/会话后自动重启，同时在 `RunEvent::Exit`、托盘退出及 `restart_app` 时主动回收）与 `external`（连接已有 Web 服务，经 `POST /api/login` 缓存 `tomato_session` Cookie 并在 `401` 时重试一次）。发起任务前通过 `POST /api/config` 对齐单文件 `novel_format`（外部不可写时温和提示或阻断散章模式）；`ProviderManager` 维护本地 FIFO 串行队列化解上游单活跃任务 `429` 限制；轮询中自动应答 `book_name_options` / `format_options` 防阻塞；任务完成后依据服务端同源时钟 `JobInfo.created_ms - 2000ms` 对比 `/api/library` 文件 `modified_ms` 定位成品并经 `/download/*path` 流式落盘至 `<app_data>/tmp-imports/<stamp>/` 自动入库后清理。

---

## 4. 视觉与交互规范（苹果风柔和视觉规范）

### 4.1 设计气质与布局原则
- **美学基准**：融合 **Apple Books / macOS** 的通透精致感与 **Typora** 的静谧阅读体验——追求通透的毛玻璃层次、柔和的弥散投影、圆润的连续圆角与胶囊控件、实体精装书般的封面质感，同时确保正文始终处于视觉绝对中心。
- **材质与圆角阶梯**：
  - 允许使用细腻的毛玻璃（`backdrop-filter: blur(18px) saturate(160%)` 配合半透明底色与 `inset 0 0 0 1px` 高光内描边）、多层级柔和弥散阴影与克制的低饱和微渐变；
  - 连续圆角阶梯：弹窗 `16px`、卡片 `12px`、书籍封面 `10px`、按钮/输入框 `8px`、筛选标签/搜索框/分段滑块 `9999px` 胶囊圆角；数值统计与进度百分比统一启用 `font-variant-numeric: tabular-nums`。
  - **悬浮层可读性保底**：直接叠在阅读正文之上的毛玻璃悬浮组件（顶栏、底栏、划词工具条、听书条、自动阅读条、边缘刻度浮标、Toast 等）背景不透明度保持在 `0.80`～`0.86` 区间，确保底层模糊文字不干扰前景文字与图标辨识度。
  - **透明窗口兼容保护**：当窗口处于摸鱼小窗模式（`html.is-mini-window`）或用户调低原生窗口透明度（`windowOpacity < 1`，`html.is-window-translucent`）时，自动关闭 `backdrop-filter` 并回退为对应主题的不透明纯色背景，避免 WebView2 分层透明窗口出现模糊渲染异常。
- **双视图架构**：
  1. **书架视图（LibraryView）**：
     - 顶部毛玻璃吸顶标题栏（应用名、居中全圆角胶囊搜索框、明暗快捷切换、系统设置弹窗入口、导入按钮、窗口最小化/最大化/关闭）。
     - 标题栏下方为紧凑双控栏：收拢自定义书架分组、iOS Segmented Control 胶囊质感阅读状态分段器（`全部`、`在读`、`未读`、`已读`）、用户自定义标签胶囊（支持右键重命名/删除与 `+` 新建标签），以及排序、批量整理与网格/列表双视图切换，最大化释放书架展示空间。
     - 主体为高留白响应式书架网格 / 列表；封面容器采用 `10px` 圆角、柔和弥散投影（`0 8px 20px rgba(0, 0, 0, 0.14)`）与左侧细腻书脊折痕/纸张光泽渐变遮罩；无封面 TXT 采用 6 组低饱和苹果风缎面微渐变搭配书脊压痕与衬线体书名排印；悬停执行柔和弹性微浮起（`transform: translateY(-3px) scale(1.015)`，`180ms`）；网格卡片统一 `3 / 4` 封面比例与固定 2 行书名占位，底部次要文字与极细阅读进度线水平对齐。
     - 支持毛玻璃右键上下文菜单（置顶/取消置顶、编辑信息与标签、重新解析目录、净化规则、打开源文件位置、移出书架）与全窗口拖放 `.txt` / `.epub` 文件及文件夹导入。
  2. **阅读视图（ReaderView）**：
     - 进入后正文为绝对中心，默认收起所有功能面板，零常驻侧栏；正文采用刊物级排版（精致章节眉题、优雅字距、短横线分隔与段落呼吸留白）。
     - 顶部毛玻璃悬浮工具栏采用绝对定位覆盖与沉浸式自动隐藏交互：无抽屉/弹窗打开时，鼠标静止 2 秒或移出顶部 48px 区域后，顶栏仅通过 `opacity` / `transform` 平滑淡出（正文零跳动），滚动条同步隐藏（鼠标移近右侧 22px 边缘时临时显现）；鼠标移入顶部 48px 区域或轻点正文中央（排除选字与交互元素）即重新唤出。顶栏包含：返回书架、书名/当前章节名、目录、书签、书内搜索、排版设置、广告净化规则、离线听书、AI 小助手、窗口置顶及窗口控制按钮。
     - 底部毛玻璃静默信息条（低对比度次要色）：左侧上一章/下一章轻按钮，中间极细全书进度线，右侧章节序号与 `tabular-nums` 百分比进度；阅读区右侧边缘提供 `10px` 宽的微缩进度刻度热区（核心 `1px` 纯色细轨 + `6px` 书签/划线短横线刻度，悬停毛玻璃信息浮标展示章节与摘要、点击直达定位，摸鱼小窗或无书签划线时自动隐藏）。
     - **摸鱼小窗失焦淡化与等宽伪装**：小窗顶栏内置「失焦自动淡化」与「等宽代码伪装」快捷图标按钮；开启 `miniAutoFade` 后仅在鼠标移出且窗口未聚焦时调用独立临时淡化接口降至 `miniIdleOpacity`（`0.15`～`0.60`），鼠标移入或窗口重新聚焦即刻恢复（不抢焦点），退出小窗或关闭开关立即强制还原透明度；开启 `miniStealthCodeMode` 时切换系统等宽字体、紧凑行距、CSS 计数器低调左侧行号列（不污染选词与复制）与 `// 章节标题` 注释头，且摸鱼小窗态自动关闭毛玻璃滤镜回退纯色。
     - 目录（TOC）、书签（支持行内备注编辑与 `Ctrl+Enter` 保存）、书内全文检索、排版面板（滑块 `@input` 纯前端预览、`@change` / 150ms 防抖落库）、AI 小助手抽屉（支持「对话 / 前情与角色」双模式切换，阶段前情提要与角色卡片独立持久化于 `book_ai_recaps`，支持增量更新、JSON 围栏容错提取与纯文本降级、一键复制）、净化规则抽屉（支持 `global`/`book` 筛选、增删改启停、内置折叠式正则试运行及“应用到当前书籍”自动重载）均以**按需唤出的毛玻璃轻量抽屉 / 弹出层**呈现，点击外部浅遮罩或按 `Esc` 立即关闭。
     - **设置弹窗（SystemSettingsDialog）**：`16px` 大圆角弹窗配合毛玻璃侧边导航栏，右侧配置区块采用 iOS/macOS Inset Grouped 圆角分组卡片，统一切换开关为苹果胶囊 Toggle，统一滑块为细轨道圆形高光拇指滑块。
     - **多引擎听书（TTS，默认本地离线优先）**：默认使用 WebView2 原生 `window.speechSynthesis`（完整保留系统音色并将 `zh-CN` / `zh-TW` / `zh-HK` 与 `Multilingual` 音色归入优先组）；同时支持在控制栏与设置页切换 **微软在线自然语音（`edge`）** 与 **自定义 OpenAI 兼容接口（`custom`）**（仅路径为空或 `/v1` 时自动补全 `/v1/audio/speech`）。网络引擎通过后端 `tts_synthesize` 合成音频返回前端以 `Blob` URL 播放，朗读第 `i` 段时并发预取第 `i+1` 段，切段/调速/切引擎/停止时取消过期预取并释放对象 URL；遇断网或接口异常弹一次提示并无缝降级回本地离线语音继续朗读，完整兼容逐句高亮跟随、翻页定位、语速 `0.8x`～`2.0x`、自动跨章与睡眠定时。

### 4.2 内置纸张主题 Token
| 主题名 | `data-theme` | 页面底层 `--bg-page` | 卡片表层 `--bg-elevated` | 控件底色 `--bg-surface` | 正文主色 `--text-primary` | 次要文字 `--text-secondary` | 强调色 `--accent` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 素白 | `paper` | `#F5F5F7` | `#FFFFFF` | `#E8E8ED` | `#1D1D1F` | `#6E6E73` | `#007AFF` |
| 羊皮 | `sepia` | `#F4ECD8` | `#FAF5E8` | `#E8DEC4` | `#3A3124` | `#7A6D5B` | `#9A6B32` |
| 护眼 | `sage` | `#E7EFE6` | `#F1F7F0` | `#D7E3D6` | `#243126` | `#5E6F60` | `#367A4B` |
| 墨夜 | `ink` | `#141415` | `#1E1E20` | `#2C2C2E` | `#F5F5F7` | `#AEAEB2` | `#0A84FF` |

### 4.3 禁止清单（克制红线）
- **严禁**任何紫蓝赛博渐变、彩虹流光渐变、霓虹发光边框（glow outline）或刺眼炫彩背景（仅允许克制的低饱和缎面微渐变与柔和弥散阴影）。
- **严禁**花哨仪表盘与过度装饰的复杂统计图表（保持简洁克制的统计弹窗与卡片）。
- **严禁**常驻臃肿左侧导航栏（主界面保持高留白专注阅读）。
- **严禁**在任何 UI 按钮、导航、提示、弹窗或空状态中使用 Emoji 充当图标（**全部图标严格统一使用 `lucide-vue-next`**）。

### 4.4 高刷流畅度与渲染保护（120Hz / 144Hz+）
- 仅在固定/吸顶悬浮控件（标题栏、工具条、抽屉、浮标、弹窗侧栏）适度使用 `backdrop-filter`，**严禁**对整个阅读正文滚动容器添加滤镜或在滚动过程中动画化 `box-shadow` / `filter`；`backdrop-filter` 容器须配合 `overflow: hidden`（或精确边界裁剪）及分层 `z-index` 阶梯避免毛边与遮挡错位。
- 透明窗口（`windowOpacity < 1`）与摸鱼小窗模式下强制关闭 `backdrop-filter` 并回退纯色底色，防止 WebView2 透明合成异常。
- 顶栏、底栏与侧边抽屉的显隐过渡**仅允许**动画化 `transform` 和 `opacity`，过渡时长克制在 `150ms`～`200ms`。
- 滚动监听器必须标记 `{ passive: true }`；进度采样使用 **`requestAnimationFrame` 合并单帧读取**，持久化写入通过 **500ms 防抖** 调用 `save_reading_progress`；切章、返回书架、窗口失焦或关闭前立即 flush 未落盘进度。
- 目录列表必须采用**轻量定高虚拟滚动**（仅渲染视口高度 + 上下各 8～10 条缓冲项），万章目录秒开且滚动顺滑。
- 正文 DOM 仅渲染当前章节；内存侧仅缓存至多 3 章（上一章、当前章、下一章）DTO 以实现近零延迟切章。

### 4.5 核心键盘快捷键（阅读视图）
- `ArrowLeft` / `ArrowRight`：上下滚动模式下为上一章 / 下一章；左右翻页模式下为上一页 / 下一页（跨章自动衔接上一章末页 / 下一章第 1 页；输入框聚焦时禁用）
- `PageUp` / `PageDown` / `Shift+Space`：向上 / 向下翻屏（翻页模式下为上一页 / 下一页）
- `Space`：未开启自动阅读时向下翻屏/翻页；已开启自动阅读微条时一键暂停 / 继续
- `A`：一键开启 / 暂停自动阅读（滚动模式为亚像素累加平滑滚屏，翻页模式为定时自动翻页）
- `I`：切换右侧「AI 阅读小助手」抽屉（摸鱼小窗下与输入框聚焦时禁用）
- `ArrowUp` / `ArrowDown`：仅在自动阅读激活时微调并防抖持久化数值（滚动模式 `±5 px/s`，翻页模式 `±1 s`）
- `Ctrl+T`：切换目录抽屉
- `Ctrl+F`：打开书内全文检索抽屉并聚焦输入框
- `Ctrl+B`：在当前位置添加书签（书签抽屉支持「书签 / 标注」双 Tab 切换管理）
- `Ctrl+,`：切换排版外观面板（含「上下滚动 / 左右平移 / 左右仿真」翻页模式、页边距调节与「跟随系统深浅色」开关）
- `Alt+M`：一键进入 / 退出极简「摸鱼小窗」模式（临时放宽最小尺寸至 `280×160`、双栏自动单栏、顶部悬停浮现拖拽与还原细栏，退出阅读页自动还原，小窗态关闭应用不覆写普通窗口默认配置）
- `F11`：切换全屏阅读
- `Esc`：依次关闭划词/批注浮层 → 最顶层弹窗/抽屉 → 退出全屏 → 保持阅读态

---

## 5. 完整项目目录结构

```text
QuietRead/
├── .gitattributes
├── .gitignore
├── LICENSE
├── README.md
├── SPEC.md
├── index.html
├── package.json
├── tsconfig.json
├── tsconfig.node.json
├── vite.config.ts
├── yarn.lock
├── src/
│   ├── main.ts
│   ├── App.vue
│   ├── env.d.ts
│   ├── assets/
│   │   └── styles/
│   │       ├── reset.css             # 轻量样式重置与滚动条极简美化
│   │       ├── tokens.css            # 四套纸张主题 CSS 变量与排版 Token
│   │       └── base.css              # 全局基础样式与合成器友好过渡工具类
│   ├── types/
│   │   ├── book.ts                   # BookSummary / BookDetail / Tag / ChapterMeta / ChapterContent
│   │   ├── reader.ts                 # ReadingProgress / Bookmark / SearchMatch / SearchResult
│   │   ├── purify.ts                 # PurifyRule / PurifyTestResult
│   │   ├── provider.ts               # BookProvider DTO、任务状态与监听扫描汇总类型
│   │   ├── settings.ts               # AppSettings / ThemeId / ZhConvertMode / SystemFont
│   │   └── error.ts                  # CommandError 与 IPC 事件载荷类型
│   ├── api/
│   │   ├── client.ts                 # 统一 invoke 包装与错误归一化
│   │   ├── books.ts                  # 书籍导入、列表、元信息、重解析、删除
│   │   ├── tags.ts                   # 标签 CRUD 与书籍打标
│   │   ├── reader.ts                 # 章节目录、正文读取、进度、书签、检索
│   │   ├── purify.ts                 # 净化规则 CRUD、测试与重应用
│   │   ├── provider.ts               # 监听目录扫描与外部书籍来源桥接 API 封装
│   │   ├── system.ts                 # 配置、系统字体、透明度、老板键、应用信息、重启
│   │   └── updater.ts                # @tauri-apps/plugin-updater 检查更新封装
│   ├── stores/
│   │   ├── settings.ts               # 全局设置与 CSS 变量实时同步
│   │   ├── library.ts                # 书架列表、标签筛选、搜索、导入队列状态
│   │   ├── reader.ts                 # 当前阅读书籍、相邻下一章单章预取缓存、目录、进度、书签、抽屉状态
│   │   ├── provider.ts               # 外部搜书、按需详情预览与下载队列状态
│   │   ├── updater.ts                # 自动更新检查、跳过版本与下载进度状态
│   │   └── toast.ts                  # 极简轻量 Toast 消息队列
│   ├── composables/
│   │   ├── useScrollProgress.ts      # passive + rAF + 500ms 防抖进度追踪与恢复
│   │   ├── useVirtualList.ts         # 定高轻量虚拟滚动（watch 动态绑定容器，服务万章目录抽屉）
│   │   ├── useReaderShortcuts.ts     # 阅读页快捷键管理
│   │   ├── useFileDrop.ts            # Tauri 2 拖放 `.txt`/`.epub` 文件监听
│   │   └── useTts.ts                 # WebView2 原生 window.speechSynthesis 离线逐段朗读
│   ├── components/
│   │   ├── layout/
│   │   │   ├── TitleBar.vue          # 极简自定义无边框标题栏
│   │   │   ├── DrawerShell.vue       # 通用无模糊侧边抽屉外壳（transform/opacity）
│   │   │   └── ToastHost.vue         # 极简轻量消息提示
│   │   ├── library/
│   │   │   ├── TagFilterBar.vue      # 单行极简状态与标签筛选条
│   │   │   ├── BookCard.vue          # 书卷感单书封面与 2px 进度线
│   │   │   ├── BookContextMenu.vue   # 右键操作菜单（支持外部来源书籍「更新连载」）
│   │   │   ├── BookMetaDialog.vue    # 编辑书名/作者/分章正则/标签弹窗
│   │   │   └── BookSearchDialog.vue  # 极简外部搜书与串行下载队列弹窗
│   │   ├── reader/
│   │   │   ├── ReaderTopBar.vue      # 顶部按需显隐阅读工具栏
│   │   │   ├── ReaderStatusBar.vue   # 底部极细静默章节与进度条
│   │   │   ├── ReaderCanvas.vue      # 高刷正文滚动容器（TXT 段落 & EPUB 净化 HTML）
│   │   │   ├── TocDrawer.vue         # 虚拟滚动目录抽屉
│   │   │   ├── BookmarkDrawer.vue    # 书签列表与备注编辑抽屉
│   │   │   ├── SearchDrawer.vue      # 全文检索抽屉（上限 200 条与安全高亮）
│   │   │   ├── AppearanceDrawer.vue  # 主题、系统字体、字号/行距/栏宽/缩进/繁简设置
│   │   │   ├── TtsControlBar.vue     # 轻量离线听书底部悬浮控制条
│   │   │   └── ImageLightbox.vue     # EPUB 插图单击放大预览层
│   │   └── settings/
│   │       ├── PurifyRuleDrawer.vue  # 广告净化规则管理与正则试运行面板
│   │       ├── SystemSettingsDialog.vue # 关闭行为、默认透明度、全局老板键、备份与关于/更新
│   │       └── UpdateDialog.vue      # 极简应用更新提示与下载进度弹窗
│   └── views/
│       ├── LibraryView.vue           # 书架主视图
│       └── ReaderView.vue            # 阅读主视图
└── src-tauri/
    ├── Cargo.toml
    ├── Cargo.lock
    ├── build.rs
    ├── tauri.conf.json
    ├── capabilities/
    │   └── default.json
    ├── icons/                        # 应用与托盘图标
    └── src/
        ├── main.rs                   # Windows 子系统入口，转发 lib::run()
        ├── lib.rs                    # 插件注册、协议挂载、托盘装配、Command 注册表
        ├── error.rs                  # AppError 枚举与 CommandError 序列化
        ├── state.rs                  # AppState（数据路径、DbManager、取消令牌、待打开队列）
        ├── protocol.rs               # quietread:// 自定义协议（EPUB 插图与封面安全分发）
        ├── provider/
        │   ├── mod.rs                # BookProvider trait、领域模型与本地 FIFO 串行队列
        │   └── tomato.rs             # Tomato-Novel-Downloader 本地托管与 Web 桥接实现
        ├── db/
        │   ├── mod.rs                # DbManager（WAL + busy_timeout + 读写连接管理）
        │   ├── migrations.rs         # user_version 增量迁移与内置默认数据
        │   ├── books_repo.rs         # books 表查询与变更
        │   ├── tags_repo.rs          # tags / book_tags 查询与变更
        │   ├── chapters_repo.rs      # chapters 批量写入与索引读取
        │   ├── reader_repo.rs        # reading_progress / bookmarks 操作
        │   ├── purify_repo.rs        # purify_rules 操作
        │   └── settings_repo.rs      # app_settings 键值读写与默认值合并
        ├── engine/
        │   ├── mod.rs                # 统一导入/重解析/删书协调层
        │   ├── encoding.rs           # BOM + UTF-8 校验 + chardetng/encoding_rs 探测与流式解码
        │   ├── purifier.rs           # 文本规范化与净化正则编译/执行
        │   ├── chapter_splitter.rs   # 中文章节正则扫描与无章 3000 字符边界切片
        │   ├── txt.rs                # TXT 导入缓存与按字节偏移读取单章
        │   ├── epub.rs               # EPUB OPF/NAV/NCX 解析、封面提取与按需读章
        │   ├── html_sanitizer.rs     # roxmltree 白名单 XHTML 清洗与原书样式剥离
        │   ├── converter.rs          # hanconv 繁简转换封装
        │   └── search.rs             # 全文流式检索（200 条硬上限、摘要截取、取消令牌）
        ├── system/
        │   ├── mod.rs
        │   ├── fonts.rs              # Windows GDI EnumFontFamiliesExW 字体枚举
        │   ├── opacity.rs            # Windows SetLayeredWindowAttributes 整窗透明度
        │   ├── secret.rs             # Windows DPAPI 本地敏感凭据加解密与降级处理
        │   ├── shortcut.rs           # 全局老板键解析、注册与显示/隐藏切换
        │   ├── single_instance.rs    # 命令行书籍路径提取与唤醒派发
        │   ├── tray.rs               # 系统托盘构建与事件处理
        │   └── watcher.rs            # Watch Folder 非递归防抖目录监听与手动扫描
        └── commands/
            ├── mod.rs
            ├── books.rs
            ├── provider.rs
            ├── tags.rs
            ├── reader.rs
            ├── purify.rs
            └── system.rs
```

---

## 6. SQLite 表结构设计（Schema v6）

时间字段统一采用 **UTC 毫秒 Unix 时间戳（`INTEGER`）**；布尔值采用 `INTEGER`（`0` / `1`）。

```sql
-- 1. 书籍主表
CREATE TABLE IF NOT EXISTS books (
    id                    TEXT PRIMARY KEY,              -- 文件 SHA-256 前 24 位小写 hex
    title                 TEXT NOT NULL,                 -- 展示书名
    author                TEXT NOT NULL DEFAULT '',      -- 作者
    description           TEXT NOT NULL DEFAULT '',      -- 简介（EPUB metadata 提取或手动填写）
    format                TEXT NOT NULL CHECK (format IN ('txt', 'epub')),
    file_hash             TEXT NOT NULL UNIQUE,          -- 完整 SHA-256（防重复导入）
    source_path           TEXT NOT NULL,                 -- 原始导入路径（重清洗 / 打开位置用）
    source_encoding       TEXT NOT NULL DEFAULT 'UTF-8', -- TXT 探测原始编码；EPUB 固定 UTF-8
    cache_path            TEXT NOT NULL,                 -- 相对 app_data_dir 的缓存路径
    cover_path            TEXT,                          -- 相对 app_data_dir 的封面路径，可空
    file_size             INTEGER NOT NULL DEFAULT 0,    -- 源文件字节数
    total_chars           INTEGER NOT NULL DEFAULT 0,    -- 统计总字符数（非空白）
    total_chapters        INTEGER NOT NULL DEFAULT 0,    -- 总章节数
    chapter_rule_override TEXT,                          -- 单书自定义分章正则，NULL 表示使用默认规则
    zh_convert_override   TEXT CHECK (zh_convert_override IN ('none', 't2s', 's2t')),
    reading_status        TEXT NOT NULL DEFAULT 'unread' CHECK (reading_status IN ('unread', 'reading', 'finished')),
    is_pinned             INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0, 1)),
    last_read_at          INTEGER,                       -- 最近阅读时间，未读为 NULL
    added_at              INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    external_source_key   TEXT,                          -- 可选外部来源唯一键（如 tomato:<book_id>）
    group_name            TEXT NOT NULL DEFAULT '',      -- 书架自定义分组名（空串表示「未分组」，v6 新增）
    group_updated_at      INTEGER NOT NULL DEFAULT 0     -- 分组归属最近变更时间戳（供 WebDAV 同步防复活，v6 新增）
);

CREATE INDEX IF NOT EXISTS idx_books_shelf_order
    ON books (is_pinned DESC, COALESCE(last_read_at, added_at) DESC);
CREATE INDEX IF NOT EXISTS idx_books_status
    ON books (reading_status);
CREATE UNIQUE INDEX IF NOT EXISTS idx_books_external_source_key
    ON books (external_source_key) WHERE external_source_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_books_group_name
    ON books (group_name);

-- 2. 分类标签表
CREATE TABLE IF NOT EXISTS tags (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);

-- 3. 书籍-标签关联表
CREATE TABLE IF NOT EXISTS book_tags (
    book_id     TEXT NOT NULL,
    tag_id      INTEGER NOT NULL,
    PRIMARY KEY (book_id, tag_id),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE,
    FOREIGN KEY (tag_id)  REFERENCES tags(id)  ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_book_tags_tag
    ON book_tags (tag_id);

-- 4. 章节索引表（TXT 使用 byte_start/byte_end，EPUB 使用 href/fragment）
CREATE TABLE IF NOT EXISTS chapters (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id        TEXT NOT NULL,
    chapter_index  INTEGER NOT NULL,                     -- 从 0 开始连续递增
    title          TEXT NOT NULL,
    level          INTEGER NOT NULL DEFAULT 0,           -- 目录层级（0 为一级）
    byte_start     INTEGER NOT NULL DEFAULT 0,           -- TXT UTF-8 缓存起始字节偏移（含）
    byte_end       INTEGER NOT NULL DEFAULT 0,           -- TXT UTF-8 缓存结束字节偏移（不含）
    href           TEXT,                                 -- EPUB 归一化内部章节路径
    fragment       TEXT,                                 -- EPUB 可选锚点 ID（不含 #）
    char_count     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (book_id, chapter_index),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_chapters_book_index
    ON chapters (book_id, chapter_index);

-- 5. 阅读进度表
CREATE TABLE IF NOT EXISTS reading_progress (
    book_id         TEXT PRIMARY KEY,
    chapter_index   INTEGER NOT NULL DEFAULT 0,
    scroll_ratio    REAL NOT NULL DEFAULT 0.0 CHECK (scroll_ratio >= 0.0 AND scroll_ratio <= 1.0),
    read_percent    REAL NOT NULL DEFAULT 0.0 CHECK (read_percent >= 0.0 AND read_percent <= 1.0),
    anchor_snippet  TEXT NOT NULL DEFAULT '',            -- 视口首行短摘录（最多 40 字符，辅助重排/重建微调定位）
    updated_at      INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

-- 6. 书签表
CREATE TABLE IF NOT EXISTS bookmarks (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id        TEXT NOT NULL,
    chapter_index  INTEGER NOT NULL,
    chapter_title  TEXT NOT NULL,
    scroll_ratio   REAL NOT NULL CHECK (scroll_ratio >= 0.0 AND scroll_ratio <= 1.0),
    excerpt        TEXT NOT NULL,                        -- 摘录上下文（最多 120 字符）
    note           TEXT NOT NULL DEFAULT '',             -- 用户可选简短备注
    created_at     INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_bookmarks_book_order
    ON bookmarks (book_id, chapter_index ASC, scroll_ratio ASC);

-- 7. 广告净化规则表
CREATE TABLE IF NOT EXISTS purify_rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    pattern      TEXT NOT NULL,                          -- 正则或普通关键词
    replacement  TEXT NOT NULL DEFAULT '',
    is_regex     INTEGER NOT NULL DEFAULT 1 CHECK (is_regex IN (0, 1)),
    is_enabled   INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    scope        TEXT NOT NULL DEFAULT 'global' CHECK (scope IN ('global', 'book')),
    book_id      TEXT,                                   -- scope='book' 时必填；'global' 时为 NULL
    priority     INTEGER NOT NULL DEFAULT 100,           -- 数值越小越先执行
    is_builtin   INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    CHECK ((scope = 'global' AND book_id IS NULL) OR (scope = 'book' AND book_id IS NOT NULL)),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_purify_scope_book
    ON purify_rules (scope, book_id, priority ASC);

-- 8. 应用与排版配置键值表
CREATE TABLE IF NOT EXISTS app_settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,                           -- JSON 编码值
    updated_at  INTEGER NOT NULL
);

-- 9. 划词高亮与笔记表（v3 新增）
CREATE TABLE IF NOT EXISTS book_highlights (
    id              TEXT PRIMARY KEY,                    -- 24 位小写十六进制哈希标识
    book_id         TEXT NOT NULL,
    chapter_index   INTEGER NOT NULL,
    quote_text      TEXT NOT NULL,
    prefix_context  TEXT NOT NULL DEFAULT '',
    suffix_context  TEXT NOT NULL DEFAULT '',
    color           TEXT NOT NULL DEFAULT 'amber' CHECK (color IN ('amber', 'sage', 'rose')),
    note            TEXT NOT NULL DEFAULT '',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_book_highlights_book_chapter
    ON book_highlights (book_id, chapter_index);

-- 10. 每日阅读统计表（v3 预建，供后续统计模块复用）
CREATE TABLE IF NOT EXISTS daily_reading_stats (
    stat_date         TEXT PRIMARY KEY,                  -- YYYY-MM-DD
    duration_seconds  INTEGER NOT NULL DEFAULT 0,
    chapters_read     INTEGER NOT NULL DEFAULT 0,
    updated_at        INTEGER NOT NULL
);

-- 11. 按书持久化 AI 阅读助手对话表（v4 新增，删书级联清理）
CREATE TABLE IF NOT EXISTS book_ai_messages (
    id             TEXT PRIMARY KEY,                     -- 随机加盐 SHA-256 前 24 位小写 hex
    book_id        TEXT NOT NULL,
    chapter_index  INTEGER NOT NULL,
    role           TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content        TEXT NOT NULL,
    quote_text     TEXT NOT NULL DEFAULT '',
    created_at     INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_book_ai_messages_book_created
    ON book_ai_messages (book_id, created_at);

-- 12. 跨设备同步删除墓碑表（v5 新增，近 30 天内阻止已删书签/高亮/AI 对话/净化规则复活）
CREATE TABLE IF NOT EXISTS sync_tombstones (
    entity_type TEXT NOT NULL CHECK (entity_type IN ('bookmark', 'highlight', 'ai_message', 'purify_rule')),
    entity_id   TEXT NOT NULL,
    deleted_at  INTEGER NOT NULL,
    PRIMARY KEY (entity_type, entity_id)
);

CREATE INDEX IF NOT EXISTS idx_sync_tombstones_deleted_at
    ON sync_tombstones (deleted_at);

-- 13. 按书独立持久化的 AI 阶段前情提要与角色卡片表（v7 新增，与普通对话解耦，删书级联清理）
CREATE TABLE IF NOT EXISTS book_ai_recaps (
    book_id             TEXT PRIMARY KEY,
    up_to_chapter_index INTEGER NOT NULL DEFAULT 0,
    summary_text        TEXT NOT NULL DEFAULT '',
    characters_json     TEXT NOT NULL DEFAULT '[]',
    updated_at          INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);
```

> 注：Schema v5 同时为 `bookmarks` 幂等增补 `sync_id TEXT`（部分唯一索引）与 `updated_at INTEGER`，为 `purify_rules` 幂等增补 `sync_id TEXT`（内置规则采用固定哈希 ID），用于跨设备 WebDAV 同步按稳定 ID 合并而不影响本地自增主键 API。

### `app_settings` 默认键集合（反序列化映射为 `AppSettings`）
| 键名 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `theme` | `"paper" \| "sepia" \| "sage" \| "ink"` | `"paper"` | 阅读纸张主题 |
| `fontFamily` | `string` | `""` | 空串表示使用默认书卷感字体栈 |
| `fontSize` | `number` | `19` | 正文字号（px，范围 `12`～`36`） |
| `fontWeight` | `number` | `400` | 字重（范围 `300`～`700`，步进 `100`） |
| `lineHeight` | `number` | `1.85` | 行高倍数（范围 `1.2`～`2.8`） |
| `paragraphSpacing` | `number` | `14` | 段落间距（px，范围 `0`～`40`） |
| `firstLineIndent` | `number` | `2` | 首行缩进（em，`0` 表示不缩进，范围 `0`～`4`） |
| `contentWidth` | `number` | `760` | 正文最大栏宽（px，范围 `480`～`1200`） |
| `pagePaddingX` | `number` | `48` | 页面水平安全留白（px，范围 `16`～`120`） |
| `zhConvert` | `"none" \| "t2s" \| "s2t"` | `"none"` | 全局默认繁简转换模式 |
| `fixLineBreaks` | `boolean` | `false` | 导入/重清洗 TXT 时是否合并非句末硬换行 |
| `readingMode` | `"scroll" \| "paginated-single" \| "paginated-dual"` | `"scroll"` | 阅读模式（恢复默认排版时重置为 `"scroll"`） |
| `autoScrollSpeed` | `number` | `48` | 自动滚屏速度（px/s，范围 `15`～`240`） |
| `autoFlipIntervalSec` | `number` | `8` | 翻页模式定时自动翻页间隔（秒，范围 `2`～`60`） |
| `followSystemTheme` | `boolean` | `false` | 是否跟随 Windows 系统深浅色自动切换主题（手动点选主题色块自动关闭） |
| `dayTheme` | `"paper" \| "sepia" \| "sage"` | `"paper"` | 跟随系统深浅色时的日间偏好纸色 |
| `nightTheme` | `"paper" \| "sepia" \| "sage" \| "ink"` | `"ink"` | 跟随系统深浅色时的夜间主题 |
| `miniWindowWidth` | `number` | `420` | 摸鱼小窗记忆逻辑宽度（px，范围 `280`～`900`，拖拽小窗后 400ms 防抖保存） |
| `miniWindowHeight` | `number` | `260` | 摸鱼小窗记忆逻辑高度（px，范围 `160`～`720`，拖拽小窗后 400ms 防抖保存） |
| `miniWindowOpacity` | `number` | `90` | 摸鱼小窗不透明度（百分比，范围 `30`～`100`） |
| `miniWindowAlwaysOnTop` | `boolean` | `true` | 进入摸鱼小窗时是否置顶显示 |
| `miniAutoFade` | `boolean` | `false` | 摸鱼小窗在鼠标移出且窗口失焦时是否自动淡化（`reset_reader_settings` 保留） |
| `miniIdleOpacity` | `number` | `0.25` | 摸鱼小窗失焦淡化不透明度（范围 `0.15`～`0.60`，`reset_reader_settings` 保留） |
| `miniStealthCodeMode` | `boolean` | `false` | 摸鱼小窗是否启用等宽字体、左侧行号列与 `//` 注释标题伪装样式（`reset_reader_settings` 保留） |
| `windowOpacity` | `number` | `1.0` | 主窗口不透明度（范围 `0.35`～`1.0`） |
| `alwaysOnTop` | `boolean` | `false` | 启动时窗口置顶偏好 |
| `closeBehavior` | `"exit" \| "tray"` | `"exit"` | 点击关闭按钮行为 |
| `bossKeyEnabled` | `boolean` | `false` | 是否启用全局老板键 |
| `bossKeyShortcut` | `string` | `"Alt+Q"` | 全局老板键组合 |
| `autoRestoreLastBook` | `boolean` | `false` | 启动时是否直接恢复上次阅读书籍 |
| `lastBookId` | `string \| null` | `null` | 上次打开的书籍 ID |
| `ignoredUpdateVersion` | `string` | `""` | 用户选择「跳过此版本」记录的远端版本号（空串表示未跳过） |
| `watchFolderEnabled` | `boolean` | `false` | 是否启用监听文件夹自动入库与追更 |
| `watchFolderPath` | `string` | `""` | 自动监听的本地目录路径（仅监听顶层目录） |
| `tomatoBridgeMode` | `"managed" \| "external"` | `"managed"` | 番茄下载器桥接模式（托管按需启动 / 连接已有服务） |
| `tomatoExePath` | `string` | `""` | 托管模式下本机 `Tomato-Novel-Downloader.exe` 路径 |
| `tomatoServerUrl` | `string` | `"http://127.0.0.1:18423"` | 外部模式下下载器 Web 服务基础地址 |
| `tomatoPassword` | `string` | `""` | 外部模式可选访问密码（Windows DPAPI `dpapi_hex:` 静态加密落盘，导出备份自动清除并 `VACUUM` 脱敏） |
| `tomatoOutputFormat` | `"epub" \| "txt"` | `"epub"` | 下载前对齐的默认单文件输出格式 |
| `opdsBaseUrl` | `string` | `""` | 标准 OPDS Atom 电子书库根目录地址（支持 OpenSearch 探测、`?q=` / `?search=` 及根目录前 100 条本地过滤） |
| `opdsUsername` | `string` | `""` | OPDS 可选 HTTP Basic Auth 用户名（仅向同源 URL 发送） |
| `opdsPassword` | `string` | `""` | OPDS 可选 HTTP Basic Auth 密码（Windows DPAPI `dpapi_hex:` 静态加密落盘，导出备份自动清除并 `VACUUM` 脱敏） |
| `ttsEngine` | `"local" \| "edge" \| "custom"` | `"local"` | 默认听书引擎（默认本地离线优先） |
| `ttsEdgeVoice` | `string` | `"zh-CN-XiaoxiaoNeural"` | 微软在线自然语音音色 ID |
| `ttsCustomUrl` | `string` | `""` | 自定义 OpenAI 兼容 TTS 接口地址（路径为空或 `/v1` 时自动补全 `/v1/audio/speech`） |
| `ttsCustomKey` | `string` | `""` | 自定义 TTS 可选 Bearer API Key（Windows DPAPI `dpapi_hex:` 静态加密落盘，导出备份自动清除并 `VACUUM` 脱敏） |
| `ttsCustomModel` | `string` | `""` | 自定义 TTS 模型名（留空请求时兜底 `"tts-1"`） |
| `ttsCustomVoice` | `string` | `""` | 自定义 TTS 音色名（留空请求时兜底 `"alloy"`） |
| `aiBaseUrl` | `string` | `""` | AI 阅读小助手 OpenAI 兼容接口地址（用户自配；自动规范化至 `.../chat/completions`，`reset_reader_settings` 保留） |
| `aiApiKey` | `string` | `""` | AI 接口 API Key（远程必填、回环地址可留空；Windows DPAPI `dpapi_hex:` 静态加密落盘，导出备份自动清除并 `VACUUM`） |
| `aiModel` | `string` | `""` | AI 模型名称（用户自配，`reset_reader_settings` 保留） |
| `aiSystemPrompt` | `string` | 内置克制阅读提示词 | AI 系统提示词（要求紧扣给定正文、不捏造未出现剧情、排版简洁；留空回退默认） |
| `webdavEnabled` | `boolean` | `false` | 是否启用 WebDAV 轻量云同步（启动静默拉取、返回书架与退出前防抖推送，`reset_reader_settings` 保留） |
| `webdavUrl` | `string` | `""` | WebDAV 服务器基础地址（兼容 123云盘 `https://webdav.123pan.cn/webdav`、坚果云 `https://dav.jianguoyun.com/dav/` 及标准服务，`reset_reader_settings` 保留） |
| `webdavUsername` | `string` | `""` | WebDAV 登录账号（`reset_reader_settings` 保留） |
| `webdavPassword` | `string` | `""` | WebDAV 应用密码（Windows DPAPI `dpapi_hex:` 静态加密落盘，导出备份与云端 `sync-state.json` 均严格清除/不上传，`reset_reader_settings` 保留） |
| `webdavSyncBooks` | `boolean` | `false` | 开启后串行同步小于 `50 MiB` 的本地 EPUB/TXT 原书文件至 `/QuietRead/books/<hash>.<ext>`（`reset_reader_settings` 保留） |
| `webdavLastSyncAt` | `number` | `0` | 最近一次 WebDAV 同步完成的 UTC 毫秒时间戳（`reset_reader_settings` 保留） |
| `shelfGroups` | `string[]` | `[]` | 书架自定义分组顺序列表（保留空分组顺序，按 `app_settings.updated_at` 参与 WebDAV 双向同步，`reset_reader_settings` 保留） |

---

## 7. Tauri Command 签名与事件契约

### 7.1 统一错误格式
所有 Command 返回 `Result<T, CommandError>`（IPC 字段统一使用 `camelCase` 序列化）：

```rust
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,    // 如 NOT_FOUND / UNSUPPORTED_FORMAT / INVALID_REGEX / IO_ERROR / DB_ERROR / CACHE_CORRUPTED / EPUB_INVALID / SHORTCUT_CONFLICT / INVALID_ARGUMENT
    pub message: String, // 面向用户的简洁中文错误说明
}
```

### 7.2 核心 DTO 概要（Rust → TS 统一 `camelCase`）
- `BookQuery { status: Option<String>, tag_id: Option<i64>, keyword: Option<String>, sort_by: Option<String>, group_name: Option<String>, ungrouped_only: Option<bool> }`（`sort_by`: `"recent" | "added" | "title" | "progress"`）
- `ShelfGroupItem { name: String, book_count: i64 }`
- `BookStatusCounts { all: i64, reading: i64, unread: i64, finished: i64 }`
- `BookSummary { id, title, author, format, cover_url, total_chars, total_chapters, reading_status, is_pinned, current_chapter_index, read_percent, tag_ids, last_read_at, added_at, external_source_key, group_name }`
- `BookDetail { summary: BookSummary, description, source_path, source_encoding, file_size, chapter_rule_override, zh_convert_override, updated_at }`
- `ImportItemResult { source_path, status: "imported" | "updated" | "up_to_date" | "duplicate" | "failed", book: Option<BookSummary>, error: Option<String> }`
- `BookMetaPatch { title: Option<String>, author: Option<String>, description: Option<String>, reading_status: Option<String>, group_name: Option<String>, chapter_rule_override: Option<Option<String>>, zh_convert_override: Option<Option<String>> }`
- `ReparseResult { book: BookDetail, used_source_file: bool, notice: Option<String> }`
- `TagItem { id, name, sort_order, book_count }`
- `ChapterMeta { chapter_index, title, level, char_count, fragment: Option<String> }`
- `ChapterContent { book_id, format: "txt" | "epub", chapter_index, title, total_chapters, char_count, paragraphs: Option<Vec<String>>, html: Option<String>, anchor_id: Option<String> }`
- `ResolvedEpubTarget { chapter_index: i64, fragment: Option<String> }`
- `ReadingProgress { book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at }`
- `SaveProgressPayload { book_id, chapter_index, scroll_ratio, anchor_snippet: String }`
- `BookmarkItem { id, book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at }`
- `CreateBookmarkPayload { book_id, chapter_index, scroll_ratio, excerpt, note: Option<String> }`
- `SearchQuery { book_id, keyword, is_regex: bool, case_sensitive: bool, limit: Option<usize> }`（`limit` 硬限 `<= 200`）
- `SearchMatch { chapter_index, chapter_title, match_index_in_chapter, snippet, highlight_start, highlight_end }`（`highlight_start` / `highlight_end` 为 Unicode 标量值索引）
- `SearchResult { book_id, keyword, matches: Vec<SearchMatch>, truncated: bool, cancelled: bool, elapsed_ms: u64 }`
- `PurifyRule { id, name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority, is_builtin, created_at, updated_at }`
- `PurifyRuleInput { id: Option<i64>, name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority }`
- `PurifyTestResult { output, match_count }`
- `AppSettings` / `AppSettingsPatch`（字段与第 6 节 `app_settings` 默认键一一对应）
- `SystemFont { family: String, recommended: bool }`
- `AppInfo { version: String, data_dir: String, db_size_bytes: u64, cache_size_bytes: u64 }`
- `RedundantCacheScanResult { orphan_cover_count: usize, orphan_cover_bytes: u64, redundant_cache_count: usize, redundant_cache_bytes: u64, total_reclaimable_bytes: u64, skipped_recent_count: usize }`
- `RedundantCacheCleanResult { removed_cover_count: usize, removed_cache_count: usize, freed_bytes: u64, failed_count: usize }`
- `BackupSummary { path: String, size_bytes: u64, book_count: i64, bookmark_count: i64, tag_count: i64, rule_count: i64, exported_or_restored_at: i64 }`
- `WebDavProgressUpdate { book_id, title, chapter_index, scroll_ratio, anchor_snippet }`
- `WebDavSyncSummary { synced_at, books_matched, books_imported, books_uploaded, progress_updated: Vec<WebDavProgressUpdate>, bookmarks_merged, highlights_merged, ai_messages_merged, rules_merged, stats_merged, groups_updated, remote_not_modified, uploaded_snapshot }`

### 7.3 全部 Tauri Command 签名列表

#### A. 书籍与导入管理（`commands/books.rs`）
```rust
#[tauri::command]
pub async fn import_books(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<ImportItemResult>, CommandError>;

#[tauri::command]
pub async fn import_or_update_book(state: State<'_, AppState>, path: String, external_source_key: Option<String>, match_by_source_path: Option<bool>) -> Result<ImportItemResult, CommandError>;

#[tauri::command]
pub async fn get_books(state: State<'_, AppState>, query: BookQuery) -> Result<Vec<BookSummary>, CommandError>;

#[tauri::command]
pub async fn get_book_status_counts(state: State<'_, AppState>, query: BookQuery) -> Result<BookStatusCounts, CommandError>;

#[tauri::command]
pub async fn list_shelf_groups(state: State<'_, AppState>) -> Result<Vec<ShelfGroupItem>, CommandError>;

#[tauri::command]
pub async fn create_shelf_group(state: State<'_, AppState>, name: String) -> Result<Vec<String>, CommandError>;

#[tauri::command]
pub async fn rename_shelf_group(state: State<'_, AppState>, old_name: String, new_name: String) -> Result<Vec<String>, CommandError>;

#[tauri::command]
pub async fn reorder_shelf_groups(state: State<'_, AppState>, groups: Vec<String>) -> Result<Vec<String>, CommandError>;

#[tauri::command]
pub async fn delete_shelf_group(state: State<'_, AppState>, name: String) -> Result<Vec<String>, CommandError>;

#[tauri::command]
pub async fn set_books_group(state: State<'_, AppState>, book_ids: Vec<String>, group_name: String) -> Result<usize, CommandError>;

#[tauri::command]
pub async fn batch_update_books_status(state: State<'_, AppState>, book_ids: Vec<String>, reading_status: String) -> Result<usize, CommandError>;

#[tauri::command]
pub async fn batch_delete_books(state: State<'_, AppState>, book_ids: Vec<String>, delete_local_cache: bool) -> Result<usize, CommandError>;

#[tauri::command]
pub async fn set_book_cover(state: State<'_, AppState>, book_id: String, image_path: String) -> Result<BookDetail, CommandError>;

#[tauri::command]
pub async fn clear_book_cover(state: State<'_, AppState>, book_id: String) -> Result<BookDetail, CommandError>;

#[tauri::command]
pub async fn get_book_detail(state: State<'_, AppState>, book_id: String) -> Result<BookDetail, CommandError>;

#[tauri::command]
pub async fn update_book_meta(state: State<'_, AppState>, book_id: String, patch: BookMetaPatch) -> Result<BookDetail, CommandError>;

#[tauri::command]
pub async fn toggle_book_pin(state: State<'_, AppState>, book_id: String) -> Result<bool, CommandError>;

#[tauri::command]
pub async fn delete_book(state: State<'_, AppState>, book_id: String) -> Result<(), CommandError>;

#[tauri::command]
pub async fn reparse_book(state: State<'_, AppState>, book_id: String) -> Result<ReparseResult, CommandError>;

#[tauri::command]
pub async fn get_pending_open_files(state: State<'_, AppState>) -> Result<Vec<String>, CommandError>;

#[tauri::command]
pub async fn reveal_book_in_explorer(state: State<'_, AppState>, book_id: String) -> Result<(), CommandError>;
```

#### B. 分类标签管理（`commands/tags.rs`）
```rust
#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>) -> Result<Vec<TagItem>, CommandError>;

#[tauri::command]
pub async fn create_tag(state: State<'_, AppState>, name: String) -> Result<TagItem, CommandError>;

#[tauri::command]
pub async fn rename_tag(state: State<'_, AppState>, tag_id: i64, name: String) -> Result<TagItem, CommandError>;

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, tag_id: i64) -> Result<(), CommandError>;

#[tauri::command]
pub async fn set_book_tags(state: State<'_, AppState>, book_id: String, tag_ids: Vec<i64>) -> Result<(), CommandError>;
```

#### C. 章节读取、进度、书签与检索（`commands/reader.rs`）
```rust
#[tauri::command]
pub async fn get_chapters(state: State<'_, AppState>, book_id: String, zh_convert: Option<String>) -> Result<Vec<ChapterMeta>, CommandError>;

#[tauri::command]
pub async fn get_chapter_content(state: State<'_, AppState>, book_id: String, chapter_index: i64, zh_convert: Option<String>) -> Result<ChapterContent, CommandError>;

#[tauri::command]
pub async fn resolve_epub_href(state: State<'_, AppState>, book_id: String, current_chapter_index: i64, target_href: String) -> Result<Option<ResolvedEpubTarget>, CommandError>;

#[tauri::command]
pub async fn get_reading_progress(state: State<'_, AppState>, book_id: String) -> Result<ReadingProgress, CommandError>;

#[tauri::command]
pub async fn save_reading_progress(state: State<'_, AppState>, payload: SaveProgressPayload) -> Result<ReadingProgress, CommandError>;

#[tauri::command]
pub async fn list_bookmarks(state: State<'_, AppState>, book_id: String) -> Result<Vec<BookmarkItem>, CommandError>;

#[tauri::command]
pub async fn create_bookmark(state: State<'_, AppState>, payload: CreateBookmarkPayload) -> Result<BookmarkItem, CommandError>;

#[tauri::command]
pub async fn update_bookmark_note(state: State<'_, AppState>, bookmark_id: i64, note: String) -> Result<BookmarkItem, CommandError>;

#[tauri::command]
pub async fn delete_bookmark(state: State<'_, AppState>, bookmark_id: i64) -> Result<(), CommandError>;

#[tauri::command]
pub async fn list_book_highlights(state: State<'_, AppState>, book_id: String) -> Result<Vec<BookHighlight>, CommandError>;

#[tauri::command]
pub async fn create_book_highlight(state: State<'_, AppState>, payload: CreateHighlightPayload) -> Result<BookHighlight, CommandError>;

#[tauri::command]
pub async fn update_book_highlight(state: State<'_, AppState>, highlight_id: String, color: Option<String>, note: Option<String>) -> Result<BookHighlight, CommandError>;

#[tauri::command]
pub async fn delete_book_highlight(state: State<'_, AppState>, highlight_id: String) -> Result<(), CommandError>;

#[tauri::command]
pub async fn search_book(state: State<'_, AppState>, query: SearchQuery) -> Result<SearchResult, CommandError>;

#[tauri::command]
pub async fn cancel_book_search(state: State<'_, AppState>) -> Result<(), CommandError>;

#[tauri::command]
pub async fn record_reading_heartbeat(state: State<'_, AppState>, delta_seconds: i64, chapters_delta: i64) -> Result<(), CommandError>;

#[tauri::command]
pub async fn get_reading_stats(state: State<'_, AppState>) -> Result<ReadingStatsSummary, CommandError>;
```

#### D. 广告净化规则（`commands/purify.rs`）
```rust
#[tauri::command]
pub async fn list_purify_rules(state: State<'_, AppState>, book_id: Option<String>) -> Result<Vec<PurifyRule>, CommandError>;

#[tauri::command]
pub async fn save_purify_rule(state: State<'_, AppState>, input: PurifyRuleInput) -> Result<PurifyRule, CommandError>;

#[tauri::command]
pub async fn toggle_purify_rule(state: State<'_, AppState>, rule_id: i64, is_enabled: bool) -> Result<(), CommandError>;

#[tauri::command]
pub async fn delete_purify_rule(state: State<'_, AppState>, rule_id: i64) -> Result<(), CommandError>;

#[tauri::command]
pub async fn test_purify_rule(pattern: String, replacement: String, is_regex: bool, sample_text: String) -> Result<PurifyTestResult, CommandError>;

#[tauri::command]
pub async fn apply_purify_rules_to_book(state: State<'_, AppState>, book_id: String) -> Result<ReparseResult, CommandError>;
```

#### E. 配置与系统集成（`commands/system.rs`）
```rust
#[tauri::command]
pub async fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError>;

#[tauri::command]
pub async fn update_app_settings(app: AppHandle, state: State<'_, AppState>, patch: AppSettingsPatch) -> Result<AppSettings, CommandError>;

#[tauri::command]
pub async fn reset_reader_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError>;

#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<SystemFont>, CommandError>;

#[tauri::command]
pub async fn set_window_opacity(window: WebviewWindow, state: State<'_, AppState>, opacity: f64) -> Result<f64, CommandError>;

#[tauri::command]
pub fn set_mini_window_mode(window: WebviewWindow, state: State<'_, AppState>, enabled: bool) -> Result<bool, CommandError>;

#[tauri::command]
pub fn set_mini_window_fade_state(window: WebviewWindow, state: State<'_, AppState>, faded: bool) -> Result<f64, CommandError>;

#[tauri::command]
pub async fn set_boss_key(app: AppHandle, state: State<'_, AppState>, enabled: bool, shortcut: String) -> Result<(), CommandError>;

#[tauri::command]
pub async fn get_app_info(state: State<'_, AppState>) -> Result<AppInfo, CommandError>;

#[tauri::command]
pub async fn scan_redundant_cache(state: State<'_, AppState>) -> Result<RedundantCacheScanResult, CommandError>;

#[tauri::command]
pub async fn clean_redundant_cache(state: State<'_, AppState>) -> Result<RedundantCacheCleanResult, CommandError>;

#[tauri::command]
pub async fn open_data_dir(state: State<'_, AppState>) -> Result<(), CommandError>;

#[tauri::command]
pub async fn export_backup(state: State<'_, AppState>, dest_path: String) -> Result<BackupSummary, CommandError>;

#[tauri::command]
pub async fn import_backup(state: State<'_, AppState>, src_path: String) -> Result<BackupSummary, CommandError>;

#[tauri::command]
pub fn restart_app(app: AppHandle);
```

#### F. 监听目录与外部书籍来源桥接（`commands/provider.rs`）
```rust
#[tauri::command]
pub async fn scan_watch_folder(app: AppHandle, state: State<'_, AppState>) -> Result<WatchScanSummary, CommandError>;

#[tauri::command]
pub fn provider_list(state: State<'_, AppState>) -> Vec<ProviderInfo>;

#[tauri::command]
pub async fn provider_check_status(state: State<'_, AppState>, provider_id: Option<String>) -> Result<ProviderStatus, CommandError>;

#[tauri::command]
pub async fn provider_search_books(state: State<'_, AppState>, provider_id: Option<String>, keyword: String) -> Result<Vec<SearchBookItem>, CommandError>;

#[tauri::command]
pub async fn provider_get_book_preview(state: State<'_, AppState>, provider_id: Option<String>, book_id: String) -> Result<BookDetailPreview, CommandError>;

#[tauri::command]
pub async fn provider_start_download(app: AppHandle, state: State<'_, AppState>, provider_id: Option<String>, book_id: String, title_hint: Option<String>, author_hint: Option<String>) -> Result<DownloadJob, CommandError>;

#[tauri::command]
pub async fn provider_cancel_download(app: AppHandle, state: State<'_, AppState>, job_id: String) -> Result<(), CommandError>;

#[tauri::command]
pub fn provider_list_jobs(state: State<'_, AppState>, provider_id: Option<String>) -> Vec<DownloadJob>;

// 多引擎语音合成
#[tauri::command]
pub fn tts_list_edge_voices() -> Vec<EdgeVoiceInfo>;

#[tauri::command]
pub async fn tts_synthesize(state: State<'_, AppState>, text: String, rate: f64, engine: Option<String>, voice: Option<String>) -> Result<TtsSynthesizeResult, CommandError>;

// AI 阅读小助手
#[tauri::command]
pub async fn list_book_ai_messages(state: State<'_, AppState>, book_id: String) -> Result<Vec<BookAiMessage>, CommandError>;

#[tauri::command]
pub async fn clear_book_ai_messages(state: State<'_, AppState>, book_id: String) -> Result<usize, CommandError>;

#[tauri::command]
pub async fn ai_chat_stream(state: State<'_, AppState>, request_id: String, book_id: String, chapter_index: i64, quote_text: String, user_prompt: String, context_text: String, history_messages: Vec<AiHistoryMessage>) -> Result<BookAiMessage, CommandError>;

#[tauri::command]
pub fn ai_cancel_stream(state: State<'_, AppState>, request_id: String) -> bool;

#[tauri::command]
pub async fn test_ai_connection(state: State<'_, AppState>) -> Result<String, CommandError>;

#[tauri::command]
pub async fn get_book_ai_recap(state: State<'_, AppState>, book_id: String) -> Result<Option<BookAiRecap>, CommandError>;

#[tauri::command]
pub async fn save_book_ai_recap(state: State<'_, AppState>, payload: SaveBookAiRecapPayload) -> Result<BookAiRecap, CommandError>;

#[tauri::command]
pub async fn generate_book_ai_recap(state: State<'_, AppState>, request_id: String, book_id: String, current_chapter_index: i64) -> Result<BookAiRecap, CommandError>;

// WebDAV 轻量云同步（commands/webdav.rs）
#[tauri::command]
pub async fn test_webdav_connection(state: State<'_, AppState>) -> Result<String, CommandError>;

#[tauri::command]
pub async fn sync_webdav_now(app: AppHandle, state: State<'_, AppState>, silent: Option<bool>) -> Result<WebDavSyncSummary, CommandError>;
```

### 7.4 后端 → 前端事件约定
| 事件名 | 载荷类型 | 触发时机 |
| --- | --- | --- |
| `app://open-files` | `{ paths: string[] }` | 单实例拦截到二次启动传入的 `.txt` / `.epub` 文件路径 |
| `app://import-progress` | `{ current: number, total: number, fileName: string, stage: "hashing" \| "normalizing" \| "indexing" \| "done" }` | 批量导入或大文件解析阶段进度上报 |
| `app://tray-toggle-pin` | `{ alwaysOnTop: boolean }` | 用户从系统托盘菜单切换窗口置顶时同步 UI 图标 |
| `app://library-updated` | `{ bookId: string, title: string, action: "imported" \| "updated" \| "up_to_date" \| "batch", totalChapters: number, source: "watch_folder" \| "watch_scan" \| "provider" \| "webdav" }` | 监听目录、外部下载器或 WebDAV 原书同步完成入库/追更后通知刷新书架与当前阅读书籍 |
| `app://provider-job-updated` | `DownloadJob` | 本地串行下载队列任务排队、进度变化、导入或终态更新 |
| `webdav://sync-completed` | `{ syncedAt: number, silent: boolean, updatedProgressBooks: WebDavProgressUpdate[], booksImported: number, annotationsUpdatedBookIds: string[], rulesMerged: number, statsMerged: number, groupsUpdated: boolean }` | WebDAV 双向同步完成后通知更新同步时间、刷新书架与分组/标注，并在当前阅读书籍进度被远端更新时平滑定位与温和提示 |
| `ai://stream-chunk` | `{ requestId: string, bookId: string, delta: string }` | AI 流式对话 SSE 增量内容片段推送 |
| `ai://stream-done` | `{ requestId: string, bookId: string, canceled: boolean, message: BookAiMessage \| null }` | AI 流式对话正常完成或用户中止（如有非空片段则附持久化消息与停止标记） |
| `ai://stream-error` | `{ requestId: string, bookId: string, message: string, partialMessage: BookAiMessage \| null }` | AI 流式对话请求失败、超时或接口返回错误（如有已生成非空片段则一并持久化返回） |

---

## 8. 分阶段路线图与验收标准（Step 2 ～ Step 6）

### Step 2：工程脚手架、窗口壳层、权限配置与 Rust 核心引擎
- **交付范围**：
  - 使用 Vite 5 + Vue 3 + TypeScript + `lucide-vue-next`（`yarn` 管理）与 Tauri 2 初始化工程结构。
  - 配置 `src-tauri/Cargo.toml` 核心依赖、`tauri.conf.json`（无边框、CSP、初始隐藏防白屏、`bundle.targets: ["nsis"]`）与 `capabilities/default.json`（无 `tauri-plugin-fs`）。
  - 实现最小前端壳层：CSS Reset、四套主题 `tokens.css`、基础 `TitleBar.vue`（拖拽、最小化、最大化/还原、关闭，全用 `lucide-vue-next`）与极简空状态占位页（复杂业务视图留待 Step 3～Step 6）。
  - 实现 Rust `error.rs`、`state.rs`、`protocol.rs`（`quietread` 自定义协议）、`db/`（WAL + `busy_timeout = 5000` + `foreign_keys = ON` + `user_version = 1` 迁移 + 全部仓库 CRUD）、`engine/`（编码探测与流式解码、文本清洗/断行修复/广告正则、`hanconv` 繁简转换、中文章节正则与无章 3,000 字符兜底切片、TXT 按字节安全读章、EPUB 元数据/NAV/NCX/空标签自闭合预处理与 HTML 白名单清洗、全文检索硬限 200 条与取消令牌）、`system/`（单实例参数捕获、Windows 字体枚举、Win32 透明度含移除 `WS_EX_LAYERED` 优化、托盘、老板键）及 `commands/` 全部 Command（含 `export_backup` / `import_backup`、`reveal_book_in_explorer`）。
- **验收标准**：
  1. `yarn build` 与 `yarn tsc --noEmit` 零错误通过（兼容 `node v18.20.4`）。
  2. `cargo check` 与 `cargo test` 零错误通过，单元测试覆盖：SQLite WAL/迁移/幂等/级联删除/备份恢复、UTF-8（有/无 BOM）与 GBK/GB18030/UTF-16 编码识别、中文复杂章节匹配、无章节短篇分段、广告行过滤与断行修复、单章字节切片零乱码读取、EPUB 空标签自闭合/样式剥离与路径穿越拒绝、全文检索 200 条截断与 Unicode 标量索引高亮。
  3. 桌面窗口基础壳层配置完备，无 Emoji 与渐变/发光样式。

### Step 3：TXT 核心引擎与极简书架视图
- **交付范围**：
  - 实现 `encoding.rs`、`purifier.rs`、`chapter_splitter.rs`、`txt.rs` 与 `engine/mod.rs`（原子写 UTF-8 缓存、SHA-256 防重、单事务批量写章索引、单章字节切片读取）。
  - 实现 `books` 与 `tags` 全部后端 Command 与仓库层。
  - 实现 `LibraryView.vue`、`TagFilterBar.vue`、`BookCard.vue`、`BookContextMenu.vue`、`BookMetaDialog.vue`、`ToastHost.vue`，支持文件对话框多选导入与拖拽导入（`.txt`）。
- **验收标准**：
  1. Rust 单元测试覆盖：UTF-8（有/无 BOM）、GBK、GB18030、UTF-16LE、UTF-16BE、前 ASCII 后 GBK 混合文件解码均无乱码；默认中文章节正则与无章节文本按 3,000 字符换行切分均不产生非法 UTF-8 字节切片或 panic；重复导入同一文件识别为 `duplicate`；删除书籍同步清理缓存文件与关联章节记录。
  2. `cargo test`、`yarn tsc --noEmit`、`yarn build` 全部通过。
  3. 书架实测可流畅导入多本 TXT（含 GBK 编码与大体积文本），支持按状态/标签/书名筛选、置顶、修改元数据、自定义分章正则重解析、打开源文件位置与删除。
  4. 视觉核查：书架符合高留白纸卷感，无渐变、霓虹边框、重阴影卡片、统计图表、左侧常驻导航栏与 Emoji 图标。

### Step 4：极简阅读视图、排版系统与高性能交互
- **交付范围**：
  - 实现 `get_chapters`、`get_chapter_content`（TXT 模式）、`get_reading_progress`、`save_reading_progress`、书签全部 Command、`list_system_fonts`、`reset_reader_settings` 与 `converter.rs`（`hanconv` 繁简实时转换）。
  - 实现 `ReaderView.vue`、`ReaderCanvas.vue`（TXT 段落渲染 + 3 章内存预取）、`ReaderTopBar.vue`（低干扰按需显隐）、`ReaderStatusBar.vue`、`TocDrawer.vue`（定高虚拟滚动）、`BookmarkDrawer.vue`、`AppearanceDrawer.vue`。
  - 实现 `useScrollProgress.ts`（`{ passive: true }` + `rAF` + 500ms 防抖 + 切章/失焦/关闭 flush；**恢复阅读位置时优先通过 `anchor_snippet` 匹配目标段落定位，未命中时再回退 `scroll_ratio`**）与 `useReaderShortcuts.ts` 全套快捷键。
- **验收标准**：
  1. IPC 仅按单章拉取正文，不存在整本传输逻辑；前后切章无明显等待，退出重进或重启应用后准确恢复上次章节与滚动比例。
  2. 四套纸张主题（`paper` / `sepia` / `sage` / `ink`）、本机 Windows 系统字体切换、字号/字重/行高/段距/首行缩进/最大栏宽/页边距与 `none`/`t2s`/`s2t` 繁简切换实时生效且持久化（不修改原始 UTF-8 缓存）。
  3. 虚拟滚动目录在 5,000+ 章模拟数据下打开顺滑、DOM 渲染节点数恒定在视口缓冲规模内。
  4. 静态代码与样式检查确认阅读滚动容器及覆盖层无大面积 `backdrop-filter` / 重 `box-shadow`，高刷屏连续快速滚动平滑跟手、进度保存无卡顿。
  5. `cargo test`、`yarn tsc --noEmit`、`yarn build` 全部通过。

### Step 5：EPUB 图文解析引擎与自定义安全协议
- **交付范围**：
  - 实现 `epub.rs`、`html_sanitizer.rs`、`protocol.rs`（`quietread` 自定义协议分发 EPUB 插图与封面）与 `resolve_epub_href`。
  - 扩展导入与拖拽链路支持 `.epub`，书架卡片正确显示提取的封面图。
  - 扩展 `ReaderCanvas.vue` 安全渲染清洗后的 EPUB HTML，支持书内章节/锚点跳转与 `ImageLightbox.vue` 插图单击放大预览；确保 EPUB 模式下主题、字号、字体、行距、繁简转换与净化规则仅作用于文本并完全接管视觉。
- **验收标准**：
  1. Rust 单元测试覆盖：EPUB 2（NCX）与 EPUB 3（NAV）目录解析、相对路径归一化、常见 XML 实体兼容、原书内联 `style`/`class`/`<style>`/`<script>`/`on*` 事件属性彻底剥离、路径穿越（`../`、反斜杠、非法 `book_id`）返回拒绝、非图片 MIME 返回 `403`。
  2. 繁简转换与净化规则处理 EPUB 章节后不破坏 HTML 标签与插图 URL。
  3. 实测导入图文 EPUB：封面在书架清晰显示，正文排版完全服从阅读器当前主题与字号（墨夜模式下无刺眼白底黑字残留），插图清晰加载且支持单击预览。
  4. `cargo test`、`yarn tsc --noEmit`、`yarn build` 全部通过。

### Step 6：全文检索、净化规则管理与系统深度集成
- **交付范围**：
  - 实现 `search.rs`（TXT / EPUB 统一流式检索、硬上限 200 条、`char_indices` 安全上下文摘要、取消令牌）与 `SearchDrawer.vue`（纯文本拆分高亮，点击跳转目标章节并提示/定位）。
  - 实现 `PurifyRuleDrawer.vue`（内置规则展示、自定义全局/单书规则增删改启停、正则即时测试 `test_purify_rule`、对当前书一键重建缓存 `apply_purify_rules_to_book`）。
  - 实现 `SystemSettingsDialog.vue`，接入关闭行为、默认透明度、全局老板键配置与**数据库一键导出备份 / 导入恢复（`export_backup` / `import_backup`）**交互入口。
  - 完成系统托盘、单实例冷/热启动、窗口透明度与老板键的前后端端到端联调。
- **验收标准**：
  1. 检索单元测试验证：命中超过 200 条时严格截断为 200 且 `truncated == true`；多字节中文摘要截取零 panic；非法正则返回 `INVALID_REGEX`；取消令牌能及时中止扫描。
  2. 二次启动 QuietRead 或携带 `.txt` / `.epub` 路径参数启动时，不产生第二个进程，自动唤醒既有主窗口并触发导入/打开。
  3. 系统托盘显示/隐藏、置顶同步、退出以及 `closeBehavior`（直接退出 / 最小化至托盘）均表现一致。
  4. 窗口不透明度在 `0.35`～`1.0` 间平滑调节且不破坏窗口拖动/阴影；全局老板键可一键隐藏与恢复主窗口，热键冲突时给出明确提示。
  5. 执行全量验证：`yarn tsc --noEmit`、`yarn build`、`cargo test` 与 `yarn tauri build`（或 `--no-bundle` 检查 Release 二进制编译）通过，生成可运行的 Windows 客户端并完成端到端冒烟核查。

---

## 9. 版本管理与交付约定
- 所有提交严格遵循 Conventional Commits：`feat:` / `fix:` / `refactor:` / `docs:` / `chore:`。
- 每个 Step 完成并通过对应构建、静态检查与测试验证后，先汇报改动摘要与验证状态，**经用户确认后再执行 `git add`、`git commit` 与 `git push`**。
- **长期强制版本号递增规范（适用于全部后续功能、修复与体验调整提交）**：
  1. **强制按 SemVer 递增**：每次涉及功能、修复或体验调整的代码提交均须递增版本号（Bug 修复 / 体验微调升修订号 `patch`，新功能 / 较大重构升次版本号 `minor`，破坏性大改升主版本号 `major`），严禁沿用上一版本号（纯文档或注释调整除外）。
  2. **全仓同步且不改包标识**：每次递增前须全局搜索旧版本号，同步更新 `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`SPEC.md` 及前端界面/设置页展示的版本常量（如有）；**始终保持 Bundle Identifier（`com.quietread.app`）不变**，确保 iPhone 覆盖安装保留本地书籍与设置。
  3. **CI 与 Tag 联动**：保持 `.github/workflows/ios-build.yml` 与 `.github/workflows/release.yml` 动态读取版本号生成产物文件名（不得硬编码旧版本）；推送 `origin/main` 后同步创建带发版说明的附注标签并推送（`vX.Y.Z`），触发自动构建并挂到对应 GitHub Release。
  4. **提交前自检**：提交前核查全仓版本号一致；凡改动涉及 `Cargo.toml` / `Cargo.lock`，必须补跑 Rust 检查（如 `cargo clippy --offline --manifest-path src-tauri/Cargo.toml -- -D warnings` 或 `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib`），并在交付汇报中明确写出「旧版本 → 新版本」和对应标签。
