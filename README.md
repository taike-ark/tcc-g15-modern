# TCC-G15 Modern · Rust Edition

<p align="left"><img src="docs/icon.png" width="88" alt="TCC-G15 Modern"></p>

> **当前 `main` 分支是 Rust v3 版本**（v3.1.1，含审计修复、诊断页、基线/趋势与标题栏按钮修复）。零第三方 crate、零 .NET 运行时、原生 Direct2D 界面。
> 原 C# / .NET 8 + WPF 版本保留在 [`csharp-main`](https://github.com/taike-ark/tcc-g15-modern/tree/csharp-main) 分支（v1.0.0，含 C# 审计修复）。

Dell G15 的现代热控工具。托盘常驻、1 Hz 采样，通过 ACPI-WMI 读写 CPU/GPU 风扇与热模式；带风扇曲线、失效保护、温度历史、诊断与自绘托盘菜单。

[![windows-build](https://github.com/taike-ark/tcc-g15-modern/actions/workflows/windows-build.yml/badge.svg)](https://github.com/taike-ark/tcc-g15-modern/actions/workflows/windows-build.yml)
![version](https://img.shields.io/badge/version-3.1.1-4C8DFF)
![platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-2F81F7)
![license](https://img.shields.io/badge/license-GPL--3.0-3FB950)

![概览](rust/docs/shot-overview-dark.png)

---

## 为什么是 Rust

| 目标 | 做法 |
|---|---|
| 常驻内存 | 无 CLR/WPF；Direct2D 硬件渲染；快照 `Copy`；历史环形缓冲一次分配 |
| 启动 | 窗口先出现，风扇扫描在硬件线程后台完成；拓扑缓存命中时跳过 WMI 全量扫描 |
| 稳态 CPU | 隐藏到托盘自动把采样放宽到 3 s；只在数据/输入变化时渲染 |
| 卡顿隔离 | UI 线程从不调用 COM；采样线程独占 WMI；界面读 seqlock 快照 |
| 安装包 | 单 exe，无需 .NET Desktop Runtime |

## 功能

- **三种模式**：自定义 / 均衡 / G 模式；均衡优先探测 USTT 160，失败回退 151。
- **自定义曲线**：CPU/GPU 独立曲线、静音/均衡/性能预设、拖拽节点、空白加点、右键删点；点「自定义」即切换模式、启用曲线并进入曲线页，编辑后立即下发引擎。两个节点之间加点默认取该温度处的曲线插值并按温度顺序插入；切到均衡 / G 模式时曲线页只读提示「固件控制，无软件曲线」，切回自定义后原曲线恢复。
- **失效保护**：温度阈值、持续/复位时长、传感器连续失败触发；命中强制 G 模式，降温恢复原模式。
- **历史**：7200 点环形缓冲（2 h）、5m/30m/2h 视图、峰值保留降采样、CSV 导出。
- **托盘与热键**：自绘托盘菜单、托盘图标采用 C# 版风格（大号 CPU 温度 + 底部模式色条；悬停提示保留 CPU/GPU 温度与 RPM/模式）、独立自启任务 `TCC-G15-Modern-Rust`、F17 默认热键。
- **设置与诊断**：主题、采样周期、导入导出、管理员重启；只读诊断页（结论条、遥测快照卡、温度+转速双序列曲线 1/5/15 分钟窗口与事件标注、PASS/WARN/FAIL 分项自检与判据、事件日志、上下文、基线偏差与诊断趋势、JSON 报告导出）；`--diagnostics` 仍可生成 Markdown 硬件自检报告。

## 文档

- [完整 Rust 使用与构建说明](rust/README.md)
- [架构设计](rust/docs/01-architecture.md)
- [C# → Rust 功能对照](rust/docs/02-parity.md)
- [性能记录](rust/docs/03-performance.md)
- [验证记录](rust/docs/05-verification.md)
- [只读诊断页](rust/docs/06-diagnostics.md)
- [v3.1.1 发布说明](rust/docs/RELEASE_NOTES-v3.1.1.md)
- [项目交接总结（含全部编号文档摘要）](docs/24-项目交接总结.md)

## 构建与运行

```powershell
cd rust
cargo test --workspace
cargo build --release
.\target\release\tccg15.exe --simulate
```

`--simulate` 使用模拟温度，不需要 Dell 硬件。当前主线测试：Rust **81/81** 通过；C# 审计版 **133/133** 通过。

## 旧版 C#

C# / .NET 8 + WPF 源码仍保留在仓库的 `src/` 与 `tests/` 中，完整文档、历史与审计修复见
[`csharp-main` 分支](https://github.com/taike-ark/tcc-g15-modern/tree/csharp-main)；该版本不再作为默认分支发布。

## 许可

GPL-3.0，见 [LICENSE](LICENSE)。本项目是 [AlexIII/tcc-g15](https://github.com/AlexIII/tcc-g15) 的独立重写，与 Dell / Alienware 无隶属关系。
