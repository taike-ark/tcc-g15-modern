# TCC-G15 Modern

<p align="left"><img src="docs/icon.png" width="88" alt="TCC-G15 Modern"></p>

> **Rust v3 并行分支**：仓库新增 [`rust/`](rust/README.md) —— 零第三方 crate、
> 无 .NET 运行时、Direct2D 全新视觉的全量 Rust 重写。本 README 描述的是 `main`
> 分支的 C# / WPF 版本；两版可同时运行，数据目录与互斥体相互独立。

Dell G15 的现代热控工具：**.NET 8 + WPF 原生重写，零第三方 NuGet**。
托盘常驻、1 Hz 采样，通过 ACPI-WMI 控制 CPU/GPU 风扇与热模式，并提供风扇曲线、失效保护、历史趋势、诊断与自绘托盘菜单。

[![windows-build](https://github.com/taike-ark/tcc-g15-modern/actions/workflows/windows-build.yml/badge.svg)](https://github.com/taike-ark/tcc-g15-modern/actions/workflows/windows-build.yml)
![version](https://img.shields.io/badge/version-1.0.0-4C8DFF)
![platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-2F81F7)
![license](https://img.shields.io/badge/license-GPL--3.0-3FB950)

> 版本说明：`main` 分支的 C# 版本为 **1.0.0**；Rust 并行分支 `rust-v3` 当前为 **3.0.1**（安装包见 Release `rust-v3.0.1`）。

![概览](docs/mockups/shot-overview-dark.png)

---

## 亮点

- **原生重写**：Core 纯逻辑、Hardware 隔离 WMI/COM 与 NVML、Ui 只依赖 Core、AppHost 负责 Windows 生命周期。
- **三种热模式**：均衡 / G 模式 / 自定义；自定义模式支持 CPU、GPU 双风扇曲线。
- **失效保护**：温度或传感器连续失败触发，自动切换 G 模式；写失败会回滚，不制造“假保护”。
- **自绘托盘菜单**：不再是系统原生 `ContextMenuStrip`，与主窗口同主题，包含状态、模式、导航、自启与退出。
- **现代界面**：五页导航、深浅/跟随系统主题、Win11 圆角；玻璃拟态默认关闭，可在设置中开启。
- **可信数据**：GPU 温度优先 NVML；AWCC 的 0℃ 被当作“无数据”，不会伪造温度。
- **可离线验证**：132 个离线测试、静态检查、GitHub Actions 全工程构建；机机已在 Dell G15 上验收。

---

## 功能

### 热控

| 功能 | 说明 |
|---|---|
| 均衡 / G 模式 | 写入 AWCC 热模式；均衡模式优先使用 USTT 160 补丁，失败回退 151 |
| 自定义曲线 | CPU/GPU 独立曲线、预设（静音/均衡/性能）、节点拖动/右键删除/空白加点 |
| 固定占空比 | 关闭曲线后回到固定占空比，兼容旧版行为 |
| 失效保护 | CPU/GPU 阈值、持续时长、复位延迟可配置；温度或传感器失败均可触发 |
| 历史 | 内存保留 2 小时，首页 5 分钟趋势；历史页支持 5m/30m/2h 与 CSV 导出 |

### 界面

- 概览：CPU/GPU 温度、RPM、占空比、传感器数量、5 分钟趋势、失效保护状态
- 风扇曲线：双曲线编辑、当前温度指针、应用后立即启用曲线并切 Custom
- 温度历史：分层图表、模式切换标记、悬停十字线
- 设置：阈值/延迟/主题/采样/自启/热键/导入导出
- 诊断：风扇表、通道自检、可复制的 Markdown 报告、`--diagnostics`

### 托盘

- 左键：显示/隐藏主窗口；双击：显示；中键：循环切换模式
- 右键：WPF 自绘菜单
  - 状态摘要（CPU/GPU 温度、RPM、健康）
  - 三种热模式分段切换
  - 显示主窗口 / 风扇曲线 / 温度历史
  - 开机自启开关、退出
- 菜单会自动避开屏幕边缘；Esc 或失焦关闭；不创建 `GlassBackdrop`，无额外位图/模糊开销

### 可靠性

- JSON 配置原子写；损坏/未知枚举回退，不整份丢配置
- 单实例、滚动日志、采样看门狗、强杀后脏状态恢复
- 退出/关机兜底恢复 Balanced，避免风扇停在自定义占空比
- 开机自启使用任务计划 `TCC-G15-Modern`（HighestAvailable），非提权启动可自动 `runas`
- 全局热键默认 **F17**，可在设置中录制；热键关闭后可再次开启

---

## 系统要求

- Windows 10 / 11 x64
- [.NET 8 Desktop Runtime](https://dotnet.microsoft.com/download/dotnet/8.0)（框架依赖发布）
- 读写风扇/模式需要管理员权限；只读查看可用 `--no-elevate`

---

## 安装与使用

### 安装版（推荐）

1. 从 [Releases](https://github.com/taike-ark/tcc-g15-modern/releases/latest) 下载 `tcc-g15-modern-setup-1.0.0.exe`。
2. 运行安装包（安装与运行需要管理员权限）。
3. 首次启动会请求 UAC；同意后可写硬件，拒绝则进入只读模式。

静默安装：

```powershell
.\tcc-g15-modern-setup-1.0.0.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-
```

### 免安装版

下载 `tcc-g15-modern-1.0.0-win-x64.zip`，解压后右键 `TccG15.exe` →「以管理员身份运行」。

### 常用操作

- 顶部模式条切换「自定义 / 均衡 / G 模式」
- 设置 → 快捷键，可录制新热键；默认 F17 在均衡 ↔ G 模式之间切换
- 托盘右键打开自绘菜单；右键菜单内可直接切换模式、打开页面、开关自启
- 关闭窗口默认行为可在设置中选择「最小化到托盘」或「退出」

---

## 数据与恢复

| 路径 | 内容 |
|---|---|
| `%APPDATA%\TccG15Modern\settings.json` | 配置（原子写） |
| `%APPDATA%\TccG15Modern\logs\app.log` | 滚动日志（2 MB × 2） |
| `%APPDATA%\TccG15Modern\session.json` | 运行标记，用于强杀后恢复 Balanced |
| `%APPDATA%\TccG15Modern\fans.json` | 风扇拓扑缓存，加速二次启动 |

- 重置配置：退出程序后删除 `settings.json`。
- 卸载：安装包会移除自启任务；配置目录默认保留，除非手动删除。

---

## 从源码构建

需要 **.NET 8 SDK** 与 PowerShell；仓库无第三方 NuGet 依赖。

```powershell
Set-ExecutionPolicy -Scope Process Bypass -Force

# 离线门禁：csc 编译 + 静态检查 + 132 项测试
.\build\gate.ps1 -Run

# 全工程构建（UI/AppHost）
dotnet build .\src\TccG15.AppHost\TccG15.AppHost.csproj -c Release

# 无硬件演示
.\src\TccG15.AppHost\bin\Release\net8.0-windows\TccG15.exe --simulate
```

出包（需要完整权限；安装包另需 Inno Setup 7）：

```powershell
.\build\publish.ps1 -Zip     # 生成 dist\app 与 ZIP
.\build\setup.ps1            # 自动先 publish，再生成 dist\tcc-g15-modern-setup-1.0.0.exe
```

---

## 架构

```
TccG15.AppHost    组合根 / 生命周期 / 托盘与弹出层 / 热键 / 诊断 / 提权
   ├── TccG15.Ui          WPF 五页 + 自绘托盘菜单（只依赖 Core，经 IShellHost / ITrayFlyoutHost 反向解耦）
   ├── TccG15.App         采样循环 / 看门狗 / JSON 存储 / 单实例 / 自启
   └── TccG15.Hardware    AWCC WMI COM / NVML
          └── TccG15.Core  纯逻辑：协议、会话、失效保护、曲线、历史（net8.0，零 IO）
```

- 依赖方向严格单向：Ui 不碰 WMI/注册表/文件系统。
- 采样线程只写不可变快照；UI 通过 seqlock 读取一致的一帧，保持零分配。
- 托盘弹出层使用独立 `TrayFlyoutWindow`，由 `TrayFlyoutController` 负责定位/焦点，不扩展 `IShellHost`。

---

## 验证

- **132/132** 离线测试；静态检查覆盖主题键、内联颜色、code-behind、依赖矩阵、版本一致性、`IShellHost` 契约、采样零 LINQ。
- `dotnet build`：0 warning / 0 error。
- GitHub Actions：全工程构建 + gate + 测试，已通过。
- 机机：Dell G15 / BIOS 1.4x / i5-10xxx / RTX 30 系 Laptop；风扇 50=CPU、51=GPU；USTT 160 可用。
- 启动（机机二次启动）：约 1.9 s 到可操作，其中硬件发现约 0.4 s（缓存命中）。

---

## 已知限制

- GPU 功耗/占用率尚未接入（NVML 通道已通）。
- 历史仅内存 2 小时；24 小时落盘未做。
- 自定义曲线弹窗打开期间温度不实时刷新。
- 玻璃拟态默认关闭；开启后仍以实色回退为主，性能优先。
- Windows 10 无 DWM 圆角。
- COM 调用仍在锁内且无超时，WMI 挂起时 UI/退出可能受影响；后续计划专用 STA 线程 + 超时队列。
- `HostRuntime` 已拆 partial，但配置更新仍是多条路径；统一 `Update()` 入口待做。

---

## 文档

| 范围 | 文档 |
|---|---|
| 逆向与协议 | [01 现状与逆向](docs/01-现状与逆向分析.md) · [06 WMI 协议](docs/06-WMI协议规格.md) · [07 源码核对](docs/07-源码核对与差异.md) |
| 架构与路线 | [02 目标架构](docs/02-现代化目标架构.md) · [05 路线图与验收](docs/05-迁移路线图与验收.md) · [14 实现链路](docs/14-项目实现链路与架构.md) |
| UI 与视觉 | [03 UI 规范](docs/03-UI设计规范.md) · [15 视觉与动效](docs/15-玻璃拟态视觉与动效.md) · [16 自定义曲线弹窗](docs/16-自定义曲线弹窗与续接状态.md) |
| 实现与交接 | [10 硬件层](docs/10-P1硬件层与自检.md) · [11 交接说明](docs/11-交接说明.md) · [12 实现与打包](docs/12-P3P4实现与P5打包.md) |
| 机机与总结 | [13 机机探测](docs/13-机机探测结果.md) · [17 项目总结](docs/17-项目总结.md) · [19 完整清单](docs/19-项目完整总结清单.md) |
| 审查与优化 | [18 代码审查](docs/18-代码审查与优化建议.md) · [20 性能优化](docs/20-性能优化建议.md) · [21 架构优化](docs/21-架构优化建议.md) · [22 审查修复](docs/22-代码审查修复记录.md) |
| 托盘菜单 | [22 托盘菜单重构方案](docs/22-托盘菜单重构方案.md) |
| 快照 | [`docs/mockups/`](docs/mockups/)：五页 × 深浅 10 张、托盘深/浅、曲线弹窗 |

> `docs/22-代码审查修复记录.md` 与 `docs/22-托盘菜单重构方案.md` 为两份独立记录，编号相同，按标题区分。

---

## 许可与来源

- 本项目是 [AlexIII/tcc-g15](https://github.com/AlexIII/tcc-g15)（GPL-3.0）的独立 .NET 8 / WPF 重写版，与其作者及 Dell / Alienware 均无隶属关系。
- 以 **GPL-3.0** 发布，全文见 [`LICENSE`](LICENSE)；来源、商标与分发义务见 [`NOTICE.md`](NOTICE.md)。
- 仓库不包含 Dell 专有二进制或反编译产物；`_reverse/`、`_source/` 仅本地保留并已加入 `.gitignore`。
- 分发安装包时请同时提供源码与许可证（GPLv3 要求）。
