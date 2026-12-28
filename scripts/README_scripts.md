# wereadCraft 脚本台账

> 记录 `scripts/` 下每个脚本：用途、输入、输出、建档时间。项目专用脚本不共享。

| 脚本 | 用途 | 输入 | 输出 | 建档时间 |
|---|---|---|---|---|
| `build.ps1` | 一键构建（debug/release）；设 `RUSTC_STAGE=1` 绕开沙箱下 build script 探测清理失败；`-Release` 时把产物复制到 `deliverables/` | 无 | `target/debug` 或 `target/release/wereadCraft.exe`、`deliverables/wereadCraft.exe` | 2026-12-28 |
