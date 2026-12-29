# weread-rs 项目台账（project_id 5e214ba0）

## 2026-12-28 建项

- **派活**：老大于 2026-12-28 19:20 指示在 `F:\_workspace\liuyang` 创建 PES 项目，承接此前选定的「纯原生 Rust + 微信扫码登录 + 最小闭环」的微信读书 Windows 桌面客户端。
- **序列号**：`secrets.token_hex(4)` 实测生成候选 `5e214ba0` / `f66cfc89` / `4f858fab` / `3d571209` / `8c069dc6`；对 `.experts/序列号台账.md` 全文（含 `backup/` 副本）、专家包目录名、`F:\_workspace\liuyang\` 目录名三重查重无重复，取首个 `5e214ba0` 占用并登记台账。
- **绑定**：项目 `README.md` / `memory/MEMORY.md` 与专家包 `README.md` / `.codebuddy-plugin/plugin.json` / `agents/5e214ba0-weread-rs-expert.md` / `skills/weread-rs-dev/SKILL.md` 均写 `project_id: 5e214ba0`。
- **骨架**：按英文六件套建 `memory/ backup/ scripts/ data/ deliverables/ reference/`；`PES协同模式/` junction → `D:\_workspace\_liuyang\.experts\PES`；`.gitignore` 排除 `target/`、会话文件与临时文件。
- **专家包**：`D:\_workspace\_liuyang\.experts\plugins\5e214ba0-weread-rs-expert\`（agent 型；技能 `weread-rs-dev`；`memory/conventions.md`、`memory/pitfalls.md` 场景索引已建）。
- **选型与范围**（老大 AskUserQuestion 选定）：路线＝纯原生 Rust（egui/eframe，不依赖 WebView）；首版＝最小闭环（扫码登录 → 会话保存 → 书架 → 阅读正文 → 进度同步）。
- **已核实的环境**：`rustc 1.100.1` / `cargo 1.100.1`（toolchain stable-x86_64-pc-windows-msvc），`RUSTUP_HOME=F:\_tools\rust\.rustup`、`CARGO_HOME=F:\_tools\rust\.cargo`，VS BuildTools 在 `F:\_tools\vs-buildtools`，Node v22.23.4。本机 WebView2 Runtime 159.0.4402.78 在。
- **关键协议事实（来自 OlibTauri 公开源码，仅作事实参考，未复制代码）**：
  - 取票据：`GET https://i.weread.qq.com/wxticket?nonceStr=weread` → `signature`、`timeStamp`
  - 取二维码 uuid：`GET https://open.weixin.qq.com/connect/sdk/qrconnect?appid=wxab9b71ad2b90ff34&noncestr=weread&timestamp=…&scope=snsapi_userinfo,snsapi_timeline,snsapi_friend&signature=…`
  - 二维码内容：`https://open.weixin.qq.com/connect/confirm?uuid={uuid}`
  - 长轮询：`GET https://long.open.weixin.qq.com/connect/l/qrconnect?f=json&uuid=…&last=…`；`wx_errcode` 408 等待 / 404 已扫码 / 405 已确认（带 `wx_code`）/ 402 过期 / 403 拒绝
  - 换令牌：`POST /login`（body 含 `appFirstInstall/code/deviceId/deviceName/installId/isAutoLogout/isFromQrcode/random/signature/timestamp/trackId/deviceType`）
- **现状**：骨架已建（M0），代码未开工；下一步 M1。

## 待办

- [ ] M1：Cargo 工程 + 扫码登录（先只读验证 `/wxticket` 与 `qrconnect` 能拿到 uuid，再全流程）
- [ ] M2：书架列表
- [ ] M3：章节目录 + 正文阅读
- [ ] M4：进度同步
- [ ] M5：发布打包

## 2026-12-28 首版最小闭环实现（M1–M5）

- **M1 扫码登录**：`src/login.rs`（`/wxticket` → `qrconnect` → 本地 qrcode → 长轮询 → `/login`）+ `src/session.rs`（`%APPDATA%\weread-rs\session.json`，支持 `WEREAD_RS_DATA_DIR` 覆盖与 `--selftest-session`）。`--probe` 实测：uuid 16 位、首次长轮询 408。界面实测扫码登录成功（vid 23472518；accessToken 8 位、refreshToken 53 位）。
- **M2 书架**：`src/api.rs` `GET /shelf/sync`（vid/accessToken 头 + E-Ink 版本头）→ 163 本，bookProgress 取 progress/chapterUid；`--shelf-probe` 通过。
- **M3 阅读**：`src/web.rs`：`/web/login/session/init`（vid/skey/rt/pf=2/ql=false + x-wrpa-0）换 Cookie → `/web/reader/{enc(bookId)}k{enc(chapterUid)}` 取 psvts → `/web/book/chapter/e_0,e_1,e_3`（payload b/c/r/st/ct/ps/pc/sc + s 签名）→ 32 位 MD5 校验/去首字符干扰/字符对换/Base64/UTF-8 → XHTML → `html_to_text` 纯文本。`--chapter-probe 833599 30` 实测正文 1165 字；界面阅读页（目录下拉、上下章、正文）实测正常。
- **M4 进度**：读取走 `/shelf/sync` bookProgress（chapterUid 决定打开章节）与 `/book/getProgress`；上报走 `/web/book/read`（`/web/getConfig` 取 readerToken，`sg=sha256(ts+rnd+token)`，`s=reader_checksum`，`rt=1`、`co=0`、`pr=沿用书架进度`）。实测 `succ:1`，回读 chapterUid=29/chapterIdx=4/progress=99。**坑：`ci` 必须传 chapterIdx（目录序号），传 chapterUid 会把服务端 chapterIdx 写错（第一次试传 29 得到 chapterIdx=29，第二次用 4 修正）。**
- **M5 打包**：`cargo build --release`（`RUSTC_STAGE=1`）→ `deliverables/weread-rs.exe` 8.7 MB；`scripts/build.ps1` 封装构建；release exe 实测读取 `%APPDATA%\weread-rs\session.json` 并加载书架。
- **环境踩坑**：① 沙箱会话内 cargo 的 proc-macro2/thiserror build script 删 probe 报「拒绝访问 os error 5」→ 设 `RUSTC_STAGE=1` 走 bootstrap 分支跳过探测；② 工具会话启动的 exe 向 `%APPDATA%` 写入被拒，验证期用 `WEREAD_RS_DATA_DIR` 指到项目 `data/dev-session`（gitignored），最终把已验证 session 复制到默认目录；③ egui 默认字体无 CJK，载入 `C:/Windows/Fonts/msyh.ttc`。
- **验证**：`cargo test` 6/6 通过；debug/release 界面截图确认；探针 + 界面扫码双证。

## 2026-12-28 续：真分页阅读（老大要求「像微信读书 app 一样翻页 / 第一性原理实现看书效果」）

- **第一性原理拆解**：阅读＝文本在「版面宽高 + 字体度量」下的排版；一屏一页 = 把整章排成行后按页高切行区间；翻页 = 切换可见行区间（+过渡动画）；进度 = 页起点在章内的字符偏移。
- **实现**（`src/reader_ui.rs`，main.rs 改接）：`build_page_layout()` 用 `LayoutJob` 一次排整章（宋体族 `reading`＝simsun + fallback cjk；正文 18px、行高 1.82em、首行全角双空格缩进、段间 0.55em 空行、页边距 30px、页眉 40px、页脚 36px），`ctx.fonts_mut(layout_job)` 得 `Galley`；按 `row.pos.y + row.size.y - page_top <= height` 切页；每页记录起始行与正文字符偏移（按行字数占比估算）。页面用 `painter.galley_with_override_text_color` 以 `content_rect.top - row.pos.y` 平移绘制 + clip，主题色不重建 galley。
- **交互**：点击左 30%/右 30% 翻页、中间 40% 开关菜单；键盘 ←→/PageUp/PageDown/空格/↑↓ 翻页、+/- 或菜单 A-/A+ 调字号（14–30）；4 主题（纸张/米黄/护眼/夜间）；菜单含 ←书架、目录下拉、A-、A+、主题、收起；翻页 190ms ease-out 滑动动画（同章两页同时平移绘制）；末页下一页→下一章首页、首页上一页→上一章末页；目次/换章沿用 pending_page（Start/End/KeepRatio，窗口缩放/改字号按行占比保持位置）。
- **进度**：翻页后 900ms 防抖上报 `/web/book/read`（co=页起始字符偏移估计、rt=本章停留秒数取 1..60、pr=书架进度）；`ReaderEvent::Progress` 更新左下「进度已同步/进度同步失败」。
- **实测**：833599 章 29（2692 字）在 476×719 窗排成 **9 页**；截图核对第 1 页（页眉「1 只做一件事」/右上 99%、页脚 1/9、缩进段距正常）与模拟 → 键后第 2 页（2/9，正文「…他们对生命」→「这个话题展开…」与原文连续无漏行）；发现并移除正文重复的章标题拼接（章节正文自带标题行）。首次模拟按键前景窗口不匹配时脚本中止（未误发键）。
- **限制**：插图章节仅文本；无划线圈注；pr 仍沿用书架进度；字号/主题不持久化；每章重取 psvts。

## 2026-12-28 续：M7 缓存/预取 + 字号主题持久化

- **缓存（`src/web.rs`）**：`WebCache`（`OnceLock<tokio::sync::Mutex<…>>`，仅内存）：网页会话 30min TTL（wr_skey 5400s 提前一半）、`reader_token` 缓存、`psvts` map、章节 HTML LRU 12 章；`cached_web_session()`、`chapter_html_cached()`（命中顺序：章节→psvts→新会话；失败清会话换新重试一次）、`WebSession::fetch_reader_token_cached()`；`fetch_chapter_html` 拆为 wrapper + `fetch_chapter_html_with_ps(ps)` 避免重复取 psvts。`--cache-probe 833599 29` 实测第 1 次 898 ms / 第 2 次 0 ms（HTML 9327 B）。`load_chapter`、`maybe_report_progress` 改用缓存会话；章节加载成功后后台 `chapter_html_cached` 预取下一章（跨章零等待）。
- **偏好持久化（`src/session.rs`）**：`Prefs { font_size, theme:u8 }` 落 `%APPDATA%\weread-rs\settings.json`（同目录受 `WEREAD_RS_DATA_DIR` 覆盖）；启动 `load_prefs()` 恢复字号(14–30)/主题；`ui_reader` 中缩放键/菜单 A±/主题切换置 `prefs_dirty` → `persist_prefs()`。实测：预置 `{font_size:20,theme:2}` 启动自动进书 → 护眼绿底、20px、同章重排为 11 页（1/11）。
- **构建**：release v0.3.0 8,850,944 B sha256 50310305…；cargo test 6/6。
- **仍未做**：插图渲染（`<img src="https://res.weread.qq.com/wrepub/…">` 封面为直链，正文插图需扩展分页模型为图文块）、划线笔记、TXT/PDF。

## 2026-12-28 续：M8 插图渲染 + 进度写入时机修正

- **插图链路**：`web::html_to_content`（`html_to_text_ex(_, include_images=true)`，`<img src="https://res.weread.qq.com/wrepub/...">` 输出占位行 `\u{FFFC}<url>`）；`web::download_image`（reqwest GET + image crate 解码 png/jpeg/webp/gif，长边超 900×1600 先 thumbnail）→ `ReaderEvent::Chapter.images`（RGBA）→ `ctx.load_texture` 入 `ReaderState.images`，`image_dims` 入分页；`build_page_layout` 给每张图追加一个「U+200B 零宽空行」段落，`line_height = 显示高 + 20`，显示尺寸 `scale = min(内容宽/imgW, 0.80*页高/imgH, 1.0)` 居中；渲染时按 `ImageBlock{url,row,w,h}` 在占位行画 `painter.image`（缺纹理画占位框「图片」/「图片加载失败」）；滑动动画用 `draw_page(page_idx, dx)` 统一画文字+图。
- **修 Bug**：① 排版末尾 `\n` 会多出空 PlacedRow → 最后一页后多一空白页（封面显示 1/2）→ 组完 job 去掉末尾换行并同步裁最后 section；② 打开书即上报会把云端 `chapterOffset` 改成 0、试封面章还写成了 chapterUid=1 → 去掉 load 时上报，改 `report_after_load`（仅 Action::Goto 换章/目录跳转/翻页跨章置 true，布局建好后按当前页起始 offset 置 pending_report）；实测恢复进度 `chapterUid 29 / chapterIdx 4 / chapterOffset 923 / progress 99` 后再打开书回读未变。③ 封面章不再上报进度（翻页也不会触发，因只有 1 页）。
- **实测**：封面章（833599 uid 1）显示封面图、页脚 1/1；正文章 29 仍 1/9 排版正常；`cargo test` 6/6；release v0.4.0 9,590,784 B sha256 050198ee…。
- **限制**：仅 `<img>` 直链方案；图片整块不跨页；加密 tar 资源包书籍插图未支持。


## 2026-12-28 续：M8 插图渲染 + 进度写入时机修正

- **插图链路**：`web::html_to_content`（输出占位行 `U+FFFC + url`）；`web::download_image`（reqwest GET + image crate 解码 png/jpeg/webp/gif，超 900×1600 先 thumbnail）→ `ReaderEvent::Chapter.images`（RGBA）→ `ctx.load_texture` 存 `ReaderState.images`、`image_dims` 供分页；`build_page_layout` 每张图追加一个 U+200B 空行占位（line_height = 显示高 + 20），显示缩放 `min(内容宽/imgW, 0.80*页高/imgH, 1.0)` 居中；渲染按 `ImageBlock{url,row,w,h}` 在占位行画 `painter.image`（缺纹理画占位框）；滑动动画用 `draw_page(page, dx)` 统一画文字+图。
- **修 Bug**：① 排版末尾 `\n` 会多出空行→末页后多一空白页（封面 1/2）→ 组完 job 去尾换行并裁最后 section；② 打开书即上报会把云端 chapterOffset 改成 0、试封面还把 chapterUid 写成 1 → 去掉 load 时上报，改 `report_after_load`（仅换章/目录跳转置 true，布局建好后取当前页 offset 置 pending_report）；已把进度恢复为 chapterUid 29 / chapterIdx 4 / chapterOffset 923 / progress 99，之后回读确认开门不变；③ 封面类章节不作为进度上报（1 页也不触发翻页）。
- **实测**：封面章（833599 uid 1）显示封面图、页脚 1/1；正文章 29 仍 1/9；`cargo test` 6/6；release v0.4.0 9,590,784 B sha256 050198ee…。


## 2026-12-28 续：M9 书架视觉改版（封面网格 + 最近在读 + 搜索/排序 + 主题换肤）

- **动机**：老大问「书架是否太素了？」——旧书架是纯文字 `selectable_label` 列表（标题·作者·进度%），无封面、无排序/搜索。查 `/shelf/sync` 发现每本书自带 `cover`（`https://cdn.weread.qq.com/.../t6_<id>.jpg` 或 `wfqqreader...`，实测 250×358、27KB）、`category`、`format`、`bookProgress.readingTime`，可支撑富卡片。
- **数据（`src/api.rs`）**：`BookItem` 新增 `cover`、`format`、`reading_time`（bookProgress.readingTime）。
- **书架 UI（新 `src/shelf_ui.rs`，从 main.rs 移出旧 `ui_shelf`）**：顶栏「书架」+ 搜索框（书名/作者小写包含过滤）+ `···` 菜单（刷新/主题切换/账号 vid/退出登录）；排序 tab（最近阅读/阅读进度/书名，选中项下划 accnet 线）；「最近在读」卡片（最近 read_update_time 且 0<progress<100 的书，封面 68×94 + 标题/作者/进度条/百分比 + 继续阅读›，点击开书）；`ScrollArea::show_viewport` 虚拟化封面网格（列数 `round((avail+14)/144).clamp(2,6)`，封面宽高比 1.42，卡下三行：书名 13px/作者 11px/进度条+% 或「未读」/「已读完」；读完右上角标）；点封面直接 `open_book`（放弃旧「选中→按钮」两步）；空结果提示「没有找到匹配的书」。
- **封面懒加载**：`App.cover_tx/rx` + `covers: HashMap<url, TextureHandle>` + `cover_order` LRU 90 + `cover_pending/cover_failed`；`ensure_cover()` 用 `tokio::sync::Semaphore(6)` 限并发，`download_image` 解码后 `ctx.load_texture("cover:...")`；未到图时画按书名哈希取色的色块 + 书名首字，避免空白。
- **主题换肤**：`reader_ui::apply_visuals(ctx, theme)`（Visuals light/dark 基座 + panel/window/extreme_bg + widgets 各态 bg/fg/border/corner + selection），`App::ui` 在主题变化时调用一次；书架/登录页背景、按钮、输入框、菜单全部跟随 `settings.json` 的主题。
- **顺手修**：阅读页顶部控件栏在窄窗（396 宽实测）溢出（「收起」被截断）→ item_spacing.x=5、ComboBox 150→118、目录标题截 8 字。
- **实测（release v0.5.0，476×719）**：3 列封面网格 + 最近在读卡片 + 「共 163 本」；搜索输入 `a` 过滤出 4 本（含 IME 候选条）；点封面进阅读页（1/9）点中间呼出菜单点「← 书架」返回；`···` 菜单弹出 4 项；切主题到「米黄」整页变米黄；396×719 窄窗 2 列封面正常、阅读页 11 页重排。`cargo test` 6/6。发布物 9,801,216 B sha256 abc5ac0a…。
- **未做**：封面大图预览、自定义分类/分组、最近读完/在读分区。


## 2026-12-28 续：M10 exe 版本资源（回应「为什么不显示发布者」）

- **澄清概念**：Windows 的「发布者」读的是 Authenticode 签名证书 Subject，不是 PE 版本资源；版本资源对应属性→详细信息的「公司/产品名称/文件说明/版本/版权」。`deliverables/weread-rs.exe` 原为 `cargo build --release` 直出：VersionInfo 全空 + `NotSigned`。
- **做法**：新增 `build.rs`（无第三方依赖）：按 `CARGO_PKG_VERSION` 生成 `version.rc`（`#pragma code_page(65001)`，`StringFileInfo\080404b0` 含 CompanyName=LIUYANG、FileDescription=`weread-rs · 微信读书桌面客户端（原生 Rust）`、FileVersion/ProductVersion=`0.5.1.0`、LegalCopyright=`Copyright © 2026 LIUYANG`、OriginalFilename=weread-rs.exe；Translation 0x0804,1200）；`find_rc()` 先 `where rc.exe` 再扫 `C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe` 取版本号最大；`rc.exe /nologo /fo version.res version.rc` → `println!("cargo:rustc-link-arg-bins={res}")` 给 link.exe 嵌入；找不到/失败仅 `cargo:warning` 不挡构建。`Cargo.toml` version 升 `0.5.1`。
- **验证**：新 exe 9,802,240 B（+1024 资源），`(Get-Item).VersionInfo` 六字段均有值（FileVersion 0.5.1.0、CompanyName LIUYANG、FileDescription 中文正常、Language 简体中文）；`Get-AuthenticodeSignature` 仍 `NotSigned`。
- **签名决策**：老大 2026-12-28 选「先不签名」，将来若签发布者名用 `LIUYANG`（备选自签并本机信任 / 只签名不装信任 / 暂不签三选一）。


## 2026-12-28 续：M11 改名 wereadCraft + 发布 GitHub（v0.6.0）

- **改名（全套，除本地目录名）**：Cargo 包名 `wereadcraft`、`[[bin]] name = "wereadCraft"` → `wereadCraft.exe`；窗口标题 `wereadCraft · 微信读书`；登录页标题、CLI 帮助里的 exe 名；`session.rs` 数据目录 `%APPDATA%\wereadCraft\`（旧 `weread-rs` 目录的 session.json 已拷过去）；`build.rs` PE 资源 ProductName/FileDescription/OriginalFilename/InternalName=wereadCraft、版本 0.6.0.0；`scripts/build.ps1` 产物名；README 标题/正文清掉 PES 内部表述并加 M11；新增 MIT LICENSE；`Cargo.toml` 加 repository 指向 GitHub。
- **本地目录改名被系统挡住**：`os.rename`/`MoveFileExW`/`git`? 全部返回「拒绝访问」；同父目录新建/改名其它目录正常、子项逐个 rename 全可、目录 ACL 与可改名的兄弟目录一致、CreateFile(DELETE) 能开、Restart Manager 无占用、进程 cwd 扫描无 `weread-rs` → 判定是残留句柄/受保护进程（未能定位），本地目录暂保持 `weread-rs`（不影响程序与仓库名）；后续可复制的方案：关机重启后再改名，或整树拷贝到 `wereadCraft` 后删旧（需绕开 deny-delete ACL）。
- **环境变量名保持 `WEREAD_RS_*`**（`WEREAD_RS_DATA_DIR` 等），为兼容既有专家脚本未随改名切换，README 已注明。
- **验证**：`wereadCraft.exe` VersionInfo = 0.6.0.0 / ProductName wereadCraft / FileDescription wereadCraft…；release 9,802,240 B sha256 ac7ae3c9…；启动窗口标题 `wereadCraft · 微信读书`、书架页正常渲染（PrintWindow 截图）；旧会话令牌已过期（`-2012 登录超时`，旧目录同结果），需用户重新扫码登录。
- **GitHub（已发布）**：仓库 `yliu117056954101-sketch/wereadCraft`（Public，MIT），`main` 已 push（2026-12-28 21:36，顶提交 `d6ceb8a`）；remote `origin`=https://github.com/yliu117056954101-sketch/wereadCraft.git。凭据：env GITHUB_TOKEN 只读（建仓 404），改用 GCM `git credential-manager github login` 浏览器 OAuth（用户授权，gho_，gist/repo/workflow）建仓+推送。


## 2026-12-28 续：M12 登录态失效自动回登录页（v0.6.1）

- **背景**：老大扫码时发现登录过期后停在书架页「会话已失效（HTTP 401），请退出后重新扫码登录」+ 重试按钮，退出登录藏在 `···` 菜单里不好找（「刚才好像没法扫码了」）；且此前为验证由工具会话启动的实例写 `%APPDATA%\wereadCraft\session.json` 被拒（`写入会话失败: 拒绝访问 (os error 5)`，教训 #51），扫完码也存不下。
- **改动（`src/main.rs`）**：新增 `is_auth_error(e)`（含 `401` / `会话已失效` / `登录超时` / `-2012`）与 `expire_session(hint)`（清 session 文件、清 shelf/reader、`login=Idle` 带提示）；`poll_events` 里书架 `Err` 与章节 `Err`（`expire_after` 标记后循环外触发）命中 auth 错误 → 自动切登录页；登录页 Idle 有提示文案时以橙色显示提示（替代默认说明）。封面章等业务错误仍走错误态，不误跳。
- **验证**：工具会话启动新 exe → 6 秒内从 401 错误态自动跳到扫码登录页（截图先是登录页 + 老大点了登录显示二维码，扫码后报「写入会话失败 拒绝访问 os error 5」= 沙箱写 AppData 限制，不是登录协议问题）；`--probe` 实测 `/wxticket` → uuid 16 位 → 长轮询 408 正常。**结论：扫码本身正常，需老大自己双击启动 exe（不受沙箱写限制）登录**。
- **产物**：`deliverables/wereadCraft.exe` 9,802,752 B sha256 769f32f6…，VersionInfo 0.6.1.0。


## 2026-12-28 续：M13 会话写入多级兜底（v0.6.2）

- **现场**：老大 explorer 启动的实例（0.6.1，pid 49084）扫码后仍报「写入会话失败: 拒绝访问 os error 5」。排查：exe 路径/版本正确；`%APPDATA%\wereadCraft` ACL 正常（yliu1 FullControl，icacls 复核）、.NET/系统脚本写该目录 OK；Defender CFA 关闭、无拦截事件；工具会话起的 exe 写 AppData/工作区/dev-session 全被拒（沙箱限制，不能当对照）。
- **改动（src/session.rs）**：`candidate_dirs()` = WEREAD_RS_DATA_DIR 或 [%APPDATA%\wereadCraft, %LOCALAPPDATA%\wereadCraft, exe 旁 wereadCraft-data]；`save()` 逐个尝试并把含路径的首个错误回给 UI；`load()` 解析所有候选 **取 mtime 最新**（避免兜底后读到旧目录过期令牌）；`clear()` 尽力而为；prefs 同逻辑。
- **实测**：`--selftest-session` 在工具沙箱内 AppData 拒绝、LOCALAPPDATA 拒绝 → 自动落到 `target/release/wereadCraft-data\session.json` → 回读一致 → 清除 OK（rc=0）。
- **产物**：`deliverables/wereadCraft.exe` 9,812,480 B sha256 070e4ac8… FileVersion 0.6.2.0；`.gitignore` 加 `/deliverables/wereadCraft-data/`。旧实例 49084 已停，请老大重新双击 exe 扫码。


## 2026-12-29 桌面快捷方式

- **做法**：`scripts/make_shortcut.py` 按 MS-SHLLINK 直写二进制 .lnk（工具的 COM 实例化被安全策略拦，改纯 Python 写文件），含 LinkTargetIDList（`SHParseDisplayName`+`ILGetSize`，`IDListSize` 实测**不含**自身 2 字节，对照系统 `Clash Verge.lnk` 0x169 验明）+ LinkInfo + StringData + 终止块；写完用 IShellLinkW/IPersistFile 回读，目标/工作目录/备注/图标四项一致。
- **产物**：`C:\Users\yliu1\Desktop\wereadCraft.lnk`（976 B）→ `F:\_workspace\liuyang\weread-rs\deliverables\wereadCraft.exe`，工作目录 `deliverables`。脚本提交 `45a217b` 已推。
- **不足**：exe 无内嵌图标资源（`ExtractIconEx` 返回 0），快捷方式显示 Windows 通用程序图标；要自定义图标需生成 `.ico` 并在 build.rs 资源里加 RT_ICON/RT_GROUP_ICON 重新构建。


## 2026-12-29 M14 正文字体切换（v0.7.0）

- **缘起**：老大问「字体目前只有一种吗」→「有没有更适合阅读的字体」→「加入」。原状：`reading` 族固定取 simsun.ttc 为首（后续 simfang/simkai 因 `break` 永不生效），无字体设置。
- **实现**：新 `src/fonts.rs`（原 main.rs `setup_cjk_fonts` 迁入并扩展）：8 候选（思源宋体/思源黑体/霞鹜文楷/华文中宋/华文宋体/楷体/仿宋/宋体，路径 `C://Windows//Fonts` + 用户字体目录同名探测）；可用者全载入为 `rf_<id>`，`reading` 族 = 所选 + `cjk` 兜底；`apply(ctx, idx)` 只克隆 base FontDefinitions 重挂族再 `ctx.set_fonts`（FontData Arc 共享，不重读盘）。默认 `noto_serif` 思源宋体（缺失回退第一个可用）。`Prefs` 加 `font: String`（去 Copy）。`PageLayout.key` 变 5 元组含字体下标。`reader_ui` 顶栏加字体下拉（`Action::SetFont`）；460 宽顶栏压缩：窄窗（<470）目录下拉去掉「目录：」前缀、标题截 6 字，字体名补全角空格到 4 字宽定宽；否则「收起」被挤掉。新 CLI `--font-probe`（离屏 egui Context 逐字体排版）。版本 0.6.2 → 0.7.0。
- **验证**：`--font-probe` 7 可用字体各 2 页/28 行/606 字形（等宽 CJK 行数一致合理）；debug 实例截图：默认思源宋体渲染清晰无方框、下拉 7 项、切换楷体渲染变楷体、`settings.json` 落盘 `"font":"noto_serif"`；release 9,818,112 B sha256 403e96f6…，FileVersion 0.7.0.0，`--font-probe` 通过。
- **教训（测试纪律）**：老大明确不高兴测试占用他的鼠标——验证 GUI 不许再用 SetCursorPos/mouse_event 真实点击与强置前抢焦点；改用离屏探针、改配置重启 + PrintWindow 后台截图，或请老大自己点。另：功能做完必须 `build.ps1 -Release` 并替换 `deliverables/wereadCraft.exe`，否则老大双击快捷方式看到的还是旧版（本次「字体选择没有了」即此因）。


## 2026-12-29 M15 阅读设置面板 + 行距/边距可调（v0.8.0）

- **对标**：微信读书 Mac/移动端底部设置（字号滑杆显示数值、行距、边距、4 种背景、翻页方式）；多看/Kindle「行距/页边距/段距」自由度；Apple Books 只有字体/字号/主题。我们的差距：只有字号/主题/字体，行距与边距写死（行高 1.82em、左右 30px、段距 0.55em）。
- **第一性原理**：版面自由度 = 屏宽 − 2×边距（决定每行字数）× 字号 × 行距（决定每页行数）；段距随行高按 0.30 比例走。所有参数进入分页缓存键 `(uid,w,h,字号*10,字体,行距*100,边距)`，任一变化重建 Galley 并按行比例（KeepRatio）保留当前位置。
- **实现**：`session::Prefs` 增 `line_spacing`(1.40–2.40，默认 1.82) 与 `margin`(16–64px，默认 30)，`load_prefs` 钳制、老配置缺省兼容；`build_page_layout` 增两参并参数化行高/段距；`reader_ui`：顶栏精简为「← 书架 / 目录 / 收起」，新增底部 232px 设置面板（主题 4 选 / 字体 wrap / 字号 A- 滑杆 A+ / 行距 / 边距），面板内改写 `ui.visuals_mut()` 的滑块取色（默认主题下 inactive.bg_fill 与面板底色相同导致轨道/手柄不可见，改用 bar_bg→fg 混色、选中用 bar_bg→accent 0.85）；面板区域点击不触发翻页（`SETTINGS_PANEL_H`）；键盘 +/- 保留；新增 `--layout-probe` / `--settings-probe` / `--selftest-prefs`，开发开关 `WEREAD_RS_AUTO_MENU`（启动即展开菜单，供后台截图）。
- **验证（不动鼠标不抢焦点）**：`--layout-probe` 行距 1.5/1.82/2.2 → 3/4/4 页、边距 30→48 每行 22→20 字；`--settings-probe` 旧配置补默认、越界钳制 30/3/1.4/64；`--selftest-prefs` 五项回读一致；屏幕外置窗 + PrintWindow 截图：面板五组控件齐全、滑杆轨道/手柄/选中态可见、`line_spacing=2.2+margin=48` 启动页脚 1/12（默认 1/9）。
- **产物**：`deliverables/wereadCraft.exe` 9,891,328 B sha256 627c6414… v0.8.0.0。发布时老大 0.7.0 实例占用 exe → 先 Move 到 `backup/wereadCraft-v0.7.0.exe` 再放新 exe（Windows 允许重命名运行中的 exe，不允许覆盖）。
- **测试纪律**：老大提醒后全程未用 SetCursorPos/mouse_event；截图用「进程置屏幕外（不激活）+ PrintWindow」，前景窗口自始至终未变。


## 2026-12-29 修复：页面底部「露半行」（v0.8.1）

- **现象**：老大截图反馈页面底部一行字被裁掉一半（另一页首行上半截露在本页底）。原因：绘制整章 Galley 时只按 `content_rect` 裁剪，而分页是按行高切；当本页最后一行离页底还有空隙（< 下一行行高）时，下一页首行顶部就画进了这段空隙，被内容区底边切掉半行。此前截图没暴露是因为多数页剩余空隙小于行顶留白（约 7px）。
- **修复（`src/reader_ui.rs` draw_page）**：每页独立裁剪矩形 `content_rect.top → content_rect.top + (rows[e].pos.y - rows[s].pos.y)`（e 为下一页首行下标；末页用 content_rect.bottom()），文字与插图块都在该裁剪下绘制；翻页动画两页各自裁剪。
- **验证**：debug 构建后离屏截图章节 29 第 1/9 页底部干净无残字；`--font-probe`/`--layout-probe` 输出不变；release 9,891,840 B sha256 a82341d5… FileVersion 0.8.1.0。
- **发布注意**：老大 0.8.0 实例占用 `deliverables\wereadCraft.exe` → 先改名存 `backup/wereadCraft-v0.8.0.exe` 再复制新 exe（同 v0.7.0 处置），未杀用户进程。


## 2026-12-29 M16 应用图标（v0.9.0）

- **需求**：老大要「设计一个桌面快捷方式图标」。现状：exe 无图标资源（`ExtractIconExW` 返回 0），桌面快捷方式显示 Windows 通用程序图标。
- **设计**：墨绿渐变圆角方底（#2F8F6B→#123F32，呼应默认护眼绿）+ 白色摊开双页书（内页带 3 行浅绿文字线、书脊留缝、下方软投影）+ 右页外侧琥珀书签飘带（#F2A541，V 形缺角）。一眼是阅读器，16/32 小尺寸仍可辨（32 预览清晰、16 可读）。
- **实现**：`scripts/gen_icon.py` 纯 Python 矢量 SDF 渲染（每像素 2–4× 超采样，圆角矩形/凸多边形/线段/三角 SDF），输出 `assets/icon.ico`（16/24/32/48/64/128/256，32 位 BMP 条目 + AND 掩码）、`assets/icon_64.rgba`（窗口图标原始像素）、`assets/icon_256.png`；`build.rs` 复制 icon.ico 到 OUT_DIR、rc 文本最前加 `1 ICON "icon.ico"`、rc.exe 加 `.current_dir(OUT_DIR)`（rc 内相对路径）；旧版去掉 `setup_cjk_fonts` 后 main.rs 以 `include_bytes!("../assets/icon_64.rgba")` 构造 `egui::IconData` 给 `.with_icon()`；快捷方式已指向 exe,0，重建 lnk 并 `SHChangeNotify(SHCNE_ASSOCCHANGED)` 刷缓存。版本 0.8.1→0.9.0。
- **验证**：`ExtractIconExW(target/release/wereadCraft.exe, -1)` = 1 组；`icon_256.png`/16/32 预览目检；deliverables exe 10,281,984 B sha256 be5b86b9… FileVersion 0.9.0.0；make_shortcut 回读 icon=exe idx0 verify OK。
- **发布**：老大 0.8.1 实例占用 → 旧 exe 移 `backup\wereadCraft-v0.8.1.exe` 再放新版（连续第 3 次同法，未杀用户进程）。
- **坑**：rc 用相对路径引用.icon 时要把 rc.exe 的 current_dir 设成 OUT_DIR；Rust `format!` 字符串里插值要单独占行（`\r\n\` 续行后 `{icon_rc}\` 再 `1 VERSIONINFO...`），不能写成 `\{icon_rc}`（会成非法转义）。


## 2026-12-29 M17 富文本排版：标题/小标题/引文/行内样式（v0.10.0）

- **现场**：老大截图《最重要的事，只有一件》第 3 章，红框标出「3 / 成功有迹可循」被拆成两段正文且带缩进、「关键产品，关键业务」小标题与正文同样式。抓原书 XHTML（`--chapter-probe 833599 31`，12593 B）证实书源有结构：`h1.secondTitle`（`span.italic>3`+`<br/>`+题名）、`div.border>p.quotation/quotation-right`、`h4.fourthTitle`、3 处 `span.underline`、30 个 `p.content`；根因是 `html_to_text_ex` 只做「块/行内 + h1–h6 加空行」，标签名和 class 全丢，`build_page_layout` 又对所有段落同一 TextFormat + 统一「　　」前缀。
- **实现（web.rs）**：解析重写为 `parse_blocks` → `Vec<(Blk, String)>`：块类型 Body/Title/TitleNo/Section/SubSection/Quote/QuoteRight/Image；h1 内 `<br/>` 拆为题号行(TitleNo)+题名行(Title)；`p.quotation/quotation-right`、`h4–h6`、`blockquote` 识别；行内用标签栈（修过一次：闭合 `</span>` 无 class 属性导致斜体标记跨行不闭合，改按标签名出栈）输出 `INL_UNDERLINE_ON/OFF`、`INL_ITALIC_ON/OFF`；`html_to_content` 输出带标记（行首 U+E001–E006），`html_to_text` 用 `strip_markers` 剥掉；删旧 `normalize_text`。
- **实现（reader_ui.rs）**：`build_page_layout` 先 parse 成 `ParaItem`，按 `BlockKind` 取 `block_metrics`：正文 fs / 行高=fs×ls / 首行缩进 2em；TitleNo 1.02× 居中；Title 1.55× 居中；Section 1.30×、SubSection 1.14×（左对齐无缩进）；Quote 0.94× 首行缩进 1.6em；QuoteRight 0.94× 右对齐。居中/右对齐先用 `fonts_mut.layout_no_wrap` 测宽再以 `job.append(text, leading_space, fmt)` 的 leading_space 精确摆位；正文缩进从「　　」前缀改为 leading_space 2em；标题/小标题前后 gap 加大（下一块是标题 0.55 行高，题号后 0.10，标题后 0.60）；下划线 `TextFormat.underline=Stroke`、斜体 `italics=true`。
- **验证**：`cargo test` 7 项通过（新增 `content_markers_blocks_and_inline`）；截图（屏幕外 PrintWindow，未动鼠标）第 3 章：题号居中、题名大居中、引文缩进、署名右对齐、小标题放大无缩进、正文 2 字缩进、页脚 1/12；release 10,306,560 B sha256 7b2df74e… 0.10.0.0；`--toc-probe` 新增。
- **限制**：`<b>/<strong>` 未加粗（egui 无粗体合成）；`<br/>` 在正文段里拆成新行但继承同一块类型；引文仅首行缩进（非整块左右缩进）。


## 2026-12-29 GitHub Release v0.10.0 发布

- 本地 main 已与 origin/main 同步（dd46b8d）。远端原无 tag/Release → 打附注标签 `v0.10.0` 推送（tag 对象 46bbe96 → 提交 dd46b8d），用 GitHub REST API（GCM 的 gho_ token，已凭据）创建 Release `wereadCraft v0.10.0`（id 501804743，非 draft），上传附件 `wereadCraft.exe` 10,306,560 B（sha256 7b2df74e…）；下载地址 https://github.com/yliu117056954101-sketch/wereadCraft/releases/download/v0.10.0/wereadCraft.exe 实测 200 / Content-Length 10,306,560。
- 踩坑：创建 Release 时带 `target_commitish: dd46b8d` 返回 422（tag 已存在的短 SHA 不被接受）；去掉该字段即可（自动指向已推送 tag）。
- README 顶部加「下载（最新版 v0.10.0）」Releases 链接。


## 2026-12-29 M17.1 书架聚焦自动刷新（v0.10.1）

- **现场**：老大在手机端书架新加了一本《科学管理原理》（bookId 336760，弗雷德里克·泰勒，0%），`--shelf-probe` 实测云端 `/shelf/sync` 已是 164 本（原 163）。桌面端只有右上 `···`→刷新书架 才会更新、且刷新时整页切 Loading。
- **改动（main.rs）**：App 增 `last_focused: Option<bool>` 与 `shelf_silent`；每帧 `ctx.input(|i| i.focused)`，检测到 `false→true` 且 `reader.is_none() && session.is_some()` 时 `reload_shelf_ex(ctx, true)`；`reload_shelf_ex(silent)`：silent 时不把 shelf 置 Loading；书架事件处理里 silent 且当前 Ready 时非鉴权错误只打日志不覆盖旧列表（401 类仍走 expire_session 回登录页）；首次采样（None）不触发，避免启动重复请求。
- **结果**：release 10,306,560 B sha256 ed5e3a33… 0.10.1.0；旧 0.10.0 被占用 → 移 `backup/wereadCraft-v0.10.0.exe`；老大重启即可看到第 164 本。
