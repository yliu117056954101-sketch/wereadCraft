# weread-rs · 微信读书 Rust 桌面客户端

- **project_id**: `5e214ba0`（与专属专家 [`5e214ba0-weread-rs-expert`](file:///D:/_workspace/_liuyang/.experts/plugins/5e214ba0-weread-rs-expert) 唯一绑定，与目录位置无关；登记于 `D:\_workspace\_liuyang\.experts\序列号台账.md`）
- **项目性质**：纯原生 Rust 的 Windows 桌面微信读书客户端（egui/eframe 自绘界面，不依赖 WebView），微信扫码登录
- **遵循规范**：[PES 协同模式](PES协同模式/README_PES协同模式.md)（`PES协同模式/` 为 junction → `D:\_workspace\_liuyang\.experts\PES`）
- **当前状态**：2026-12-28 建项（骨架就位，代码未开工）

## 一、目标与首版范围

老大 2026-12-28 选定：**纯原生 Rust 路线** + **最小闭环**。

| 序号 | 首版功能 | 说明 |
|---|---|---|
| 1 | 扫码登录 | Rust 自绘二维码：`/wxticket` 取票据 → 微信 `qrconnect` 取 uuid → 本地生成二维码 → 长轮询 `long.open.weixin.qq.com` → `/login` 换令牌 |
| 2 | 会话保存 | `vid` / `access_token` / `refresh_token` / `device_id` 落本地文件（不进 git） |
| 3 | 书架列表 | 拉取书架并展示（书名 / 作者 / 进度） |
| 4 | 阅读正文 | 选书 → 章节目录 → 章节正文 → egui 内滚动排版 |
| 5 | 进度同步 | 读取已有进度；退出阅读时上报 |

暂不做（后续按需）：搜索、划线/想法、本地导入、快捷键/自动翻页、深色主题、宽屏排版。

## 二、参考项目（只读借鉴协议与思路，不复制其源码）

| 仓库 | 许可 | 可借鉴点 |
|---|---|---|
| `shiyi-0x7f/OlibTauri` | GPL-3.0 | Rust 独立实现的扫码登录流程（`src-tauri/src/weread/qr_login.rs`、`client.rs`、`api.rs`）：接口路径、参数、长轮询错误码、登录 body 字段 |
| `dengcb/weixin-reader-desktop`（艾特阅读） | MIT | Tauri 壳 + 注入增强的思路；本机实测其 WebView2 渲染进程缺失导致黑窗（见专家包 `memory/pitfalls.md`） |
| `nianqianha/WeReadDownloader` | — | eframe/egui + 扫码会话的桌面界面参考 |
| `tw93/pake`、`l1xnan/weread` | — | 网页壳路线（本项目不采用） |

> 约束：OlibTauri 为 GPL-3.0，本项目**不复制其代码**，只依据公开协议事实独立实现，并在源码注释注明参考来源；如后续要复用其代码，须整体按 GPL-3.0 发布。

## 三、目录结构（PES 标准英文六件套）

- `PES协同模式/`：目录 junction → `D:\_workspace\_liuyang\.experts\PES`
- `memory/`：项目台账（`MEMORY.md`：阶段、决策、待办、验证记录）
- `backup/`：备份与回退（`版本备份台账.md`；二进制/交付物快照放这里，保留最近 20 个）
- `scripts/`：项目专用脚本＋脚本台账 `README_scripts.md`（Rust 主源码待 M1 开工时再定落点，如 `src/`、`Cargo.toml` 在项目根）
- `data/`：结构化数据（会话、缓存等，敏感内容不入库）
- `deliverables/`：可执行成品（`weread-rs.exe` 及发布包）
- `reference/`：只读参考资料（协议笔记、上游参考摘录）

## 四、边界与风险

1. **非官方接口**：扫码登录与书架/章节/进度接口来自对微信读书客户端的公开逆向资料，非官方开放能力；随时可能变更或失效。
2. **仅供个人学习自用**：不传播、不批量抓取、不导出传播；注意账号风控。
3. **敏感数据**：`session.json`（含令牌）只落本机用户目录且被 `.gitignore` 排除，日志不得打印令牌。
4. **不越界**：只做本项目；其他课题项目不碰。

## 五、里程碑

- [x] M0 建项（2026-12-28）：序列号 `5e214ba0`、专家包、英文六件套骨架、junction、git 首次提交
- [ ] M1 脚手架 + 扫码登录跑通（二维码显示 → 手机确认 → 拿到令牌并存盘）
- [ ] M2 书架列表
- [ ] M3 章节目录 + 正文阅读
- [ ] M4 阅读进度读取与上报
- [ ] M5 打包发布（`deliverables/`）
