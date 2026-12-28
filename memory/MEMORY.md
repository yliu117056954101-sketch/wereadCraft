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
