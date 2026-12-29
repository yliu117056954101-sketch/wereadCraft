# wereadCraft 脚本台账

> 记录 `scripts/` 下每个脚本：用途、输入、输出、建档时间。项目专用脚本不共享。

| 脚本 | 用途 | 输入 | 输出 | 建档时间 |
|---|---|---|---|---|
| `build.ps1` | 一键构建（debug/release）；设 `RUSTC_STAGE=1` 绕开沙箱下 build script 探测清理失败；`-Release` 时把产物复制到 `deliverables/` | 无 | `target/debug` 或 `target/release/wereadCraft.exe`、`deliverables/wereadCraft.exe` | 2026-12-28 |
| `make_shortcut.py` | 在桌面生成 `wereadCraft.lnk`（按 MS-SHLLINK 直写二进制，不依赖 WScript.Shell COM）；写完用 IShellLinkW 回读校验目标/工作目录/备注/图标 | 无（路径为脚本内常量） | `%USERPROFILE%\Desktop\wereadCraft.lnk` | 2026-12-29 |
