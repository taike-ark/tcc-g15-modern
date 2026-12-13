# TCC-G15 Modern · Rust v3.0.0

零第三方 crate、单 exe、原生 Direct2D 的 Dell G15 风扇/温度控制工具。
与 C# 版并存：使用独立互斥体（`Local\TccG15Modern.Rust.Instance`）和独立数据目录
`%APPDATA%\TccG15Rust`，不会覆盖 C# 版配置。

## 运行

1. 需要 **Windows 10/11 x64**。
2. 双击 `tccg15.exe`，在 UAC 弹窗点「是」（读取/写入 AWCC WMI 需要管理员）。
3. 关闭窗口默认最小化到托盘；托盘图标右键可切换模式/显示主窗口。
4. 默认热键 **F17**（Dell G 键）；若被 C# 版或其他程序占用，程序会降级并在日志记录。

首次启动会尝试从 C# 版的 `%APPDATA%\TccG15Modern\settings.json` 迁移配置（模式、曲线等），
仅在 Rust 配置不存在时执行。

## 命令行

```powershell
# 只读硬件自检（生成 diagnostics-*.md 并复制路径到剪贴板）
.\tccg15.exe --diagnostics

# 60 秒真实硬件性能基准（窗口打开，结束自动退出）
.\tccg15.exe --perf --bench 60

# 无硬件模拟（用于界面/回归）
.\tccg15.exe --simulate

# 安全模式：只读，不写风扇/模式
.\tccg15.exe --safe-mode

# 离屏截图（12 张）
.\tccg15.exe --shot-all .\shots --simulate

# 查看全部参数
.\tccg15.exe --help
```

## 数据与卸载

- 配置/日志/诊断：`%APPDATA%\TccG15Rust`
  （不可写时回退到 `%TEMP%\TccG15Rust`）
- 卸载：删除 `tccg15.exe`；如启用过自启，删除计划任务 `TCC-G15-Modern-Rust`；
  可选删除 `%APPDATA%\TccG15Rust`。
- 退出时会把硬件恢复到 **Balanced**；若进程被强杀，重启后按配置模式重新写入。

## 安全说明

- 温度阈值/失效保护默认开启：CPU >95 ℃ 或 GPU >85 ℃ 持续 8 s 触发 100% 风扇；
  传感器失败也会触发（可在设置页关闭）。
- `--safe-mode` 或只读模式不会写任何风扇/模式。
- 这是非官方工具，使用风险自负；请先阅读仓库 `LICENSE`（GPL-3.0）与 `NOTICE.md`。

## 文档

- `docs/01-architecture.md` 架构
- `docs/02-parity.md` 与 C# 版的功能对照
- `docs/03-performance.md` 性能实测（真机 2.75 s/60 s、76 MB）
- `docs/04-visual-system.md` 视觉系统
- `docs/05-verification.md` 验证报告（含真机诊断与修复记录）
- `shot-real-mode.png` 真机界面
