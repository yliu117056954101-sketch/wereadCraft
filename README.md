# wereadCraft · 微信读书桌面客户端（原生 Rust）

纯原生 Rust 写的 Windows 桌面微信读书客户端：egui/eframe 自绘界面，**不依赖 WebView / WebView2**；微信扫码登录，之后可浏览书架（封面网格 / 搜索 / 排序 / 最近在读）、真分页阅读（翻页动画、插图、4 主题、字号、8 款正文字体切换）、阅读进度同步。

**下载（最新版 v0.10.1）**：[Releases · wereadCraft.exe](https://github.com/yliu117056954101-sketch/wereadCraft/releases/latest)（x64 单文件免安装，双击即用；也可从源码用 `cargo build --release` 自建）。

> 非官方项目：接口来自对微信读书客户端的公开逆向资料，随时可能变更或失效；仅供个人学习自用，请勿用于批量抓取或传播。exe 未做代码签名，Windows 会提示未知发布者。

## 一、目标与首版范围

设计取向：**纯原生 Rust 路线** + **最小闭环**（扫码登录 → 书架 → 阅读 → 进度同步）。

| 序号 | 首版功能 | 说明 |
|---|---|---|
| 1 | 扫码登录 | Rust 自绘二维码：`/wxticket` 取票据 → 微信 `qrconnect` 取 uuid → 本地生成二维码 → 长轮询 `long.open.weixin.qq.com` → `/login` 换令牌 |
| 2 | 会话保存 | `vid` / `access_token` / `refresh_token` / `device_id` 落本地文件（不进 git） |
| 3 | 书架列表 | 拉取书架并展示（书名 / 作者 / 进度） |
| 4 | 阅读正文 | 选书 → 章节目录 → 章节正文 → egui 内滚动排版 |
| 5 | 进度同步 | 读取已有进度；退出阅读时上报 |

暂不做（后续按需）：搜索、划线/想法、本地导入、快捷键/自动翻页、深色主题、宽屏排版。

## 二、实现与用法

| 模块 | 文件 | 说明 |
|---|---|---|
| 界面 | `src/main.rs` | egui/eframe：登录页（二维码）→ 书架页 → 阅读页；窗口图标取 `assets/icon_64.rgba` |
| 图标资源 | `assets/` + `scripts/gen_icon.py` | 应用图标：墨绿圆角方底 + 白色摊开书页 + 琥珀书签（呼应默认护眼绿主题）；纯 Python 矢量 SDF 渲染输出 `icon.ico`（16–256 多尺寸）、`icon_64.rgba`（eframe 窗口图标）、`icon_256.png`（预览）；`build.rs` 以 `1 ICON` 资源编进 exe，资源管理器/桌面快捷方式/任务栏/标题栏统一显示 |
| 字体 | `src/fonts.rs` | 正文字体注册与切换：启动载入界面 CJK 兜底字体 + 本机可用候选正文字体（键 `rf_<id>`）；`reading` 族 = 所选字体 + `cjk` 兜底；运行时切换只重建字族再 `ctx.set_fonts`（FontData 共享 Arc，不重读盘）；`--font-probe` 离屏自检 |
| 书架页 | `src/shelf_ui.rs` | **封面网格**（封面懒加载 + LRU 90 张缓存 + 书名首字色块占位）；「最近在读」卡片（封面+进度条+继续阅读）；搜索书名/作者；排序 tab（最近阅读/阅读进度/书名）；单行三行文字卡（书名/作者/进度条+百分比/读完角标）；点封面直接开书；主题配色跟随 `settings.json` |
| 阅读排版/翻页 | `src/reader_ui.rs` | **真分页**：整章用 egui 真实字体度量排成一个 `Galley` → 按可用高度切页；翻页＝切换行区间并平移绘制（190ms 滑动动画）；左 30% 上一页 / 右 30% 下一页 / 中间 40% 呼出菜单；键盘 `← →` `PageUp/PageDown/空格` 翻页、`+/-` 字号；4 主题（纸张/米黄/护眼/夜间）；页眉章节名+进度%、页脚页码+进度细线；跨章自动衔接；**插图块**（占位行 + 纹理绘制 + 异步下载解码，长边限 900×1600）；**字号/主题/字体/行距/页边距持久化**到 `settings.json`；**底部阅读设置面板**（点页面中间呼出）：主题 4 选、字体（思源宋体/思源黑体/霞鹜文楷/华文中宋/华文宋体/楷体/仿宋/宋体，装了才列出，默认思源宋体）、字号/A- A+ 滑杆、行距滑杆（1.40–2.40，行高=字号×倍数，段距=0.30 行高）、边距滑杆（16–64px），任一参数变化进入分页缓存键并即时重排、按行比例保持当前位置；**按块类型排版**：章标题（h1）题号小字居中 + 题名 1.55× 居中，节标题 h2/h3 1.30×，小标题 h4–h6 1.14×，引文（p.quotation）0.94× 首行缩进、署名（quotation-right）右对齐，正文 2 字首行缩进；下划线/斜体按行内段保留；后台预取下一章；开发 env `WEREAD_RS_AUTO_OPEN` / `WEREAD_RS_AUTO_CHAPTER` / `WEREAD_RS_AUTO_MENU` |
| 扫码登录 | `src/login.rs` | `/wxticket` → `qrconnect` → 本地二维码 → 长轮询 → `/login` 换令牌；`--probe` 只读探针 |
| 会话 | `src/session.rs` | `%APPDATA%\wereadCraft\session.json`（可用 `WEREAD_RS_DATA_DIR` 覆盖）；`--selftest-session` |
| 移动端接口 | `src/api.rs` | `/shelf/sync` 书架、`/book/chapterInfos` 目录；`--shelf-probe` |
| 网页正文/进度 | `src/web.rs` | `/web/login/session/init` 换 Cookie；`/web/reader/{b}k{c}` 取 `psvts`；`/web/book/chapter/e_0,1,3` 取正文分片并解码；`/web/getConfig` 取 readerToken；`/web/book/read` 上报进度；`html_to_content` 保留 `<img>` 占位（￼<url>）+ 块/行内排版标记（`BLK_TITLE/TITLE_NO/SECTION/SUBSECTION/QUOTE/QUOTE_RIGHT`、`INL_UNDERLINE/ITALIC`，私用区 U+E001–E013；`html_to_text` 出口剥标记）；`download_image` 解码（png/jpeg/webp/gif）；**三级缓存**（会话 30min / psvts / 章节 LRU 12 章）+ 失效重试 |

**运行**：直接双击 `deliverables\wereadCraft.exe`（首次显示「微信扫码登录」，微信扫码确认后进入书架：顶部搜索书名/作者，tab 切排序，点「最近在读」卡片或任一封面直接开书；右上 `···` 菜单可刷新/切主题/退出登录；**窗口从其它应用切回时自动静默刷新书架**（同步手机/网页端新加的书，不闪 Loading、失败保留原列表）。登录过期（HTTP 401 / -2012 登录超时）时自动清会话并回到扫码登录页，并提示「登录已过期，请重新扫码登录」）。阅读页里点击页面左/右翻页、点中间呼出菜单：顶栏「← 书架 / 目录下拉 / 收起」，底部为阅读设置面板（主题 / 字体 / 字号 / 行距 / 边距，拖动或点选即时生效并落盘）；或键盘 `← → PageUp PageDown 空格`、`+ -` 调字号。
**命令行探针**（开发用）：`--probe`、`--selftest-session`、`--shelf-probe`、`--chapter-probe <bookId> <chapterUid>`（可加 `WEREAD_DUMP_TEXT/WEREAD_DUMP_HTML` 导出）、`--cache-probe <bookId> <chapterUid>`（同章取两次验证缓存）、`--font-probe`（离屏验证字体载入/切换/分页）、`--toc-probe <bookId>`（打印目录 uid/idx/level/字数/标题）、`--layout-probe`（离屏验证行距/边距对分页的影响）、`--settings-probe`（打印读到的偏好，验证缺省与钳制）、`--selftest-prefs`（偏好写入→回读一致性）。
**数据目录（多级兜底）**：会话与偏好优先存 `%APPDATA%\wereadCraft\`；若被系统/安全策略拒绝写入，自动依次尝试 `%LOCALAPPDATA%\wereadCraft\`、exe 同目录 `wereadCraft-data\`（可用 `WEREAD_RS_DATA_DIR` 强制指定）；读取时取多个候选里最新的一份。
**开发用环境变量**：保留 `WEREAD_RS_*` 前缀（`WEREAD_RS_DATA_DIR` / `WEREAD_RS_AUTO_OPEN` / `WEREAD_RS_AUTO_CHAPTER` / `WEREAD_RS_AUTO_MENU`），为兼容既有专家脚本未随改名切换。
**图标**：`python scripts\gen_icon.py` 重新生成 `assets/` 下三个产物（改设计改脚本里的配色/几何常量即可）；`build.rs` 把 `icon.ico` 经 `rc.exe` 编进 exe 的图标资源（资源 ID 1），`src/main.rs` 同时把 `icon_64.rgba` 设为窗口图标；桌面快捷方式 `wereadCraft.lnk` 的图标位置指向 exe 第 0 号图标，无需改快捷方式。
**构建**：`powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Release`（脚本内设 `RUSTC_STAGE=1`，原因见专家包 pitfalls 坑 3）。`build.rs` 在构建时生成 `version.rc` → 调 Windows SDK `rc.exe` 编译 → 以 `cargo:rustc-link-arg-bins` 把 `.res` 嵌入 exe（版本资源：公司 `LIUYANG`、产品 `weread-rs`、文件说明、文件/产品版本随 `Cargo.toml`）。

**已实测（2026-12-28）**：书架页新 UI：476×719 窗 3 列封面网格（书名/作者/进度条齐显示，读完有角标）、「最近在读」卡片显示《最重要的事，只有一件》99%、搜索框输入 `a` 过滤出 4 本、菜单弹出正常、点封面直接进阅读页并从 `← 书架` 返回、菜单切主题到「米黄」整页换肤；`cargo build --release` 产物 9,801,216 B；`--cache-probe 833599 29` 第 1 次 898 ms / 第 2 次 0 ms（html 9327 字节，缓存命中）；预置 `settings.json {font_size:20,theme:2}` 启动后页面为护眼绿、20px、同章重排 11 页（1 / 11）；扫码登录成功（vid 23472518，令牌落盘）；书架 163 本；`833599` 目录 27 章；章节 29 正文 2692 字按 476×719 窗排版为 **9 页**，第 1→2 页翻页截图核对（页眉「1 只做一件事」/右上 99%、页脚「1 / 9」→「2 / 9」、首行缩进与段距正常、翻页前后文字连续无漏行）；30 号章节正文解码 1165 字；进度上报 `succ:1`，`getProgress` 回读 chapterUid=29 / chapterIdx=4 / progress=99。 插图：封面章（uid 1）显示封面图并排版为 1/1（图片按版面宽度等比居中）；只打开书不写云端进度（回读 chapterOffset 保持 923），仅翻页/换章才上报；

**已实测（2026-12-29）**：字体切换（M14，v0.7.0）：`--font-probe` 可用正文字体 7 个（霞鹜文楷未装不列出），默认 `[noto_serif]` 思源宋体，7 款各自排版 606 字样本均为 2 页 / 28 行 / 606 字形；截图核对默认思源宋体与切成楷体后的正文渲染（无方框、字形清晰）、下拉菜单 7 项、`settings.json` 落盘 `"font": "noto_serif"`；顶栏在 460 宽默认窗口下「← 书架 / 目录 / 字体 / A- / A+ / 主题 / 收起」全部可见（窄窗走紧凑标签）。

**已实测（2026-12-29）**：阅读设置面板（M15，v0.8.0）：`--layout-probe`（460 窗/600 高/18 号）行距 1.50→3 页、1.82→4 页、2.20→4 页，边距 30→每行 22 字、48→每行 20 字；`--settings-probe` 老版 `{font_size:20,theme:2}` 缺省补 `font="" line_spacing=1.82 margin=30`，越界值钳制到 `font_size=30 theme=3 line_spacing=1.4 margin=64`；`--selftest-prefs` 五项写入→回读一致；后台截图（不动鼠标不抢焦点）核对：设置面板显示主题/字体/字号/行距/边距五组控件、滑杆轨道与选中态可见；`settings.json` 设 `line_spacing=2.2, margin=48` 启动后正文左右留白明显变宽、每页行数减少、页脚由 1/9 变 1/12。

**已实测（2026-12-29）**：富文本排版（M17，v0.10.0）：对照 `--chapter-probe 833599 31` 抓到的原书 XHTML（`h1.secondTitle` 内 `span.italic>3` + `<br/>` + 题名、`div.border > p.quotation/quotation-right`、`h4.fourthTitle`、`span.underline`），`cargo test` 新增 `content_markers_blocks_and_inline` 等 7 项全过；截图核对第 3 章《成功有迹可循》：题号「3」居中、题名居中大字号、引文首行缩进 1.6 字、署名右对齐、`关键产品，关键业务` 左对齐放大不加缩进、正文恢复 2 字首行缩进，页脚 1/12；`--font-probe`（604 字/604 字形）与 `--layout-probe` 正常。

**修复（2026-12-29，v0.8.1）**：页面底部「露半行」——整章 Galley 一次性平移绘制时只按内容区裁剪，分页边界外下一行顶部会从本页底部剩余空隙里露出来（截图可见被裁掉一半的字）；现按本页行区间 `[s, e)` 的底边（下一行行顶）额外裁剪，逐页独立 `clip_rect`，翻页动画两页各自裁剪。修复后截图核对章节 29 第 1/9 页底部无残字，`--font-probe` / `--layout-probe` 结果不变。

**已知限制**：⓪ exe 未做 Authenticode 代码签名（当前未签名，老大选择暂不做）→ Windows 的「发布者」字段仍为空或未知发布者；文件属性 → 详细信息里的公司、产品、说明、版本、版权已由 `build.rs` 嵌入。① 只支持 EPUB 格式书籍正文（TXT 书走 `t_0/t_1`、PDF 未支持）；② 插图仅支持 `<img src="https://res.weread.qq.com/...">` 直链（样书封面实测可用；若插图走加密 tar 资源包则显示占位/失败），图片整块不跨页、不内嵌环绕；③ 进度上报的 `pr` 沿用书架进度百分比（`co` 按页起始字符偏移估算；打开书本身不写进度）；④ 无划线圈注/笔记；书架无封面大图预览/无自定义分类；⑤ 缓存仅在进程内，重启后首次打开仍需约 0.9 秒；⑥ 正文字体依赖系统已装字体（缺霞鹜文楷等则不列出）；egui 对可变字体只取默认实例，不产生粗体、也不读取字重轴；⑦ 富文本只识别常见语义标签与 class（h1–h6、p.quotation/quotation-right、span.underline/italic、u/i/em）；`<b>/<strong>` 不单独加粗（无粗体字形可用），`<img>` 仅 https 直链。

## 三、参考项目（只读借鉴协议与思路，不复制其源码）

| 仓库 | 许可 | 可借鉴点 |
|---|---|---|
| `shiyi-0x7f/OlibTauri` | GPL-3.0 | 移动端扫码登录、`/shelf/sync`、`/book/chapterInfos` 等接口口径（仅取事实，未复制代码） |
| `adv2disc/weread-omni` | MIT | 网页阅读鉴权与章节正文解码算法（`src/api/web-reader.ts`）+ 接口目录 `docs/endpoints.md` |
| `Loongphy/wereadx` | MIT | 网页端进度上报 `/web/book/read` 载荷与 `sg/s` 签名、`getConfig` readerToken（`src/apis/web/book.ts`） |
| `dengcb/weixin-reader-desktop`（艾特阅读） | MIT | 产品形态参考；本机实测其 WebView2 渲染进程缺失导致黑窗（见专家包 `memory/pitfalls.md` 坑 1） |
| `nianqianha/WeReadDownloader`、`tw93/pake`、`l1xnan/weread` | — | eframe 界面 / 网页壳路线参考（未采用） |

> 约束：OlibTauri 为 GPL-3.0，本项目**不复制其代码**；weread-omni/wereadx 为 MIT，算法已用 Rust 独立重写并在源码注释注明来源。如后续复用 GPL 代码，须整体按 GPL-3.0 发布。

## 四、目录结构

- `memory/`：项目台账（`MEMORY.md`：阶段、决策、待办、验证记录）
- `backup/`：备份与回退（`版本备份台账.md`；二进制/交付物快照放这里，保留最近 20 个）
- `scripts/`：项目专用脚本＋脚本台账 `README_scripts.md`（Rust 主源码待 M1 开工时再定落点，如 `src/`、`Cargo.toml` 在项目根）
- `data/`：结构化数据（会话、缓存等，敏感内容不入库）
- `deliverables/`：可执行成品（`wereadCraft.exe` 及发布包）
- `reference/`：只读参考资料（协议笔记、上游参考摘录）

## 五、边界与风险

1. **非官方接口**：扫码登录与书架/章节/进度接口来自对微信读书客户端的公开逆向资料，非官方开放能力；随时可能变更或失效。
2. **仅供个人学习自用**：不传播、不批量抓取、不导出传播；注意账号风控。
3. **敏感数据**：`session.json`（含令牌）只落本机用户目录且被 `.gitignore` 排除，日志不得打印令牌。
4. **不越界**：只做本项目；其他课题项目不碰。

## 六、里程碑

- [x] M0 建项（2026-12-28）：序列号 `5e214ba0`、专家包、英文六件套骨架、junction、git 首次提交
- [x] M1 扫码登录跑通（2026-12-28）：二维码显示 → 手机确认 → 令牌存盘（自检 + 界面实测）
- [x] M2 书架列表：163 本，按最近阅读排序，显示进度
- [x] M3 章节目录 + 正文阅读：目录下拉、上下章、正文解码
- [x] M4 阅读进度：书架进度读取 + `/web/book/read` 上报（界面显示「进度已同步」）
- [x] M5 打包发布：`deliverables/wereadCraft.exe`（release 8.7 MB）
- [x] M6 看书效果（2026-12-28）：真分页排版 + 翻页（点击分区/键盘/滑动动画）+ 4 主题 + 字号 + 页眉页脚 + 跨章衔接 + 翻页进度防抖上报
- [x] M7 体验优化（2026-12-28）：三级缓存 + 下一章预取 + 字号/主题持久化（`settings.json`）+ `--cache-probe`
- [x] M8 插图与进度修正（2026-12-28）：`html_to_content` 提取 `<img>` 直链 → 异步下载解码 → 分页占位行 + 纹理绘制（封面实测 1/1）；去掉排版末尾换行避免空白尾页；打开书不再上报（保留云端续读位置），仅翻页/换章上报
- [x] M9 书架视觉改版（2026-12-28）：封面网格（懒加载+LRU）、最近在读卡片、搜索、排序 tab、主题跟随（`egui::Visuals` 换肤）、点封面直接开书；发布 v0.5.0
- [x] M10 可执行文件元数据（2026-12-28）：`build.rs` 嵌入 PE 版本资源（公司 LIUYANG / 产品 wereadCraft / 说明 / 版本 0.5.1.0 / 版权）；「发布者」需 Authenticode 签名，暂未签；发布 v0.5.1
- [x] M11 改名 wereadCraft + 开源发布（2026-12-28）：包名 `wereadcraft` / 二进制 `wereadCraft.exe` / 窗口标题 / `%APPDATA%\wereadCraft` 数据目录 / 版本资源统一为 wereadCraft（v0.6.0）；旧会话已迁移
- [x] M12 登录态失效自动回登录页（2026-12-28）：书架/正文请求返回 HTTP 401 / -2012 时自动清会话并切到扫码登录页带提示（v0.6.1）
- [x] M13 会话写入兜底（2026-12-28）：AppData 不可写时依次退到 `%LOCALAPPDATA%\wereadCraft`、exe 旁 `wereadCraft-data`；读取取最新会话；错误信息带出错路径（v0.6.2）
- [x] M14 正文字体切换（2026-12-29）：新 `src/fonts.rs`（8 候选/本机 7 可用/默认思源宋体），顶栏字体下拉，`settings.json` 增 `font` 字段，版式缓存键含字体下标，切字体按行比例保留页位置重排；`--font-probe` 离屏自检（v0.7.0）
- [x] M15 阅读设置面板 + 行距/边距可调（2026-12-29）：底部设置面板（主题/字体/字号/行距/边距，对标微信读书底部设置）；版式新增 `line_spacing`（行高=字号×倍数，段距=0.30 行高）与 `margin`（左右边距）并进入分页缓存键；`settings.json` 增 `line_spacing`/`margin`（老配置缺省兼容、越界钳制）；顶栏精简为「返回/目录/收起」；新增 `--layout-probe`、`--settings-probe`、`--selftest-prefs` 与开发开关 `WEREAD_RS_AUTO_MENU`（v0.8.0）
- [x] 修复（2026-12-29，v0.8.1）：分页绘制按页行区间裁剪，消除页底下一行顶部露出的半行残字
- [x] M17.1 书架自动刷新（2026-12-29，v0.10.1）：窗口重新获得焦点且停在书架页时静默调用 `/shelf/sync` 更新书架（`reload_shelf_ex(silent=true)`：不切 Loading、非鉴权错误不覆盖旧列表）；实测云端书架 164 本含新加《科学管理原理》（336760）
- [x] M17 富文本排版（2026-12-29）：`web.rs` 重写 XHTML 解析为块列表，`html_to_content` 输出块/行内标记（标题 h1 题号+题名、节标题 h2/h3、小标题 h4–h6、引文/署名、下划线/斜体），`html_to_text` 剥标记保持纯文本；`reader_ui.rs` 按块类型取字号/行高/对齐/缩进（居中与右对齐用 `leading_space` 精确摆位），正文改为 `leading_space` 2 字缩进；标题/小标题前后留白加大；`--toc-probe` 新增；`cargo test` 7 项通过（v0.10.0）
- [x] M16 应用图标（2026-12-29）：`scripts/gen_icon.py` 生成多尺寸 `assets/icon.ico` + `icon_64.rgba` + `icon_256.png`；`build.rs` 嵌入 PE 图标资源（`ExtractIconExW` 可数出 1 组），eframe 窗口/任务栏图标同源；桌面快捷方式沿用 exe 第 0 号图标并刷新图标缓存（v0.9.0）
