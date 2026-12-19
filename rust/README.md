# TCC-G15 Modern · Rust Edition

> **当前 `main` 分支（v3.0.1）**：零第三方 crate、零运行时依赖、原生 Direct2D 界面。
> C# / .NET 8 版本保留在 `csharp-main` 分支，作为回退基线与 A/B 对照。

Dell G15 的现代热控工具，用 Rust 全量重写。托盘常驻、1 Hz 采样，通过
`root\WMI:AWCCWmiMethodFunction` 读写 CPU/GPU 风扇与热模式；带风扇曲线、失效保护、
温度历史、诊断与自绘托盘菜单。

![概览](docs/shot-overview-dark.png)

<table>
<tr>
<td><img src="docs/shot-curve-dark.png" alt="风扇曲线" width="49%"></td>
<td><img src="docs/shot-history-dark.png" alt="温度历史" width="49%"></td>
</tr>
<tr>
<td><img src="docs/shot-settings-dark.png" alt="设置" width="49%"></td>
<td><img src="docs/shot-overview-light.png" alt="浅色概览" width="49%"></td>
</tr>
</table>

---

## 为什么是 Rust

这一版不是「换语言碰运气」，而是把性能目标拆成可验证的几件事：

| 目标 | 做法 |
|---|---|
| 常驻内存 | 无 CLR/WPF；Direct2D 硬件渲染；快照 `Copy`；历史环形缓冲一次分配 |
| 启动 | 窗口先出现，风扇扫描在硬件线程后台完成；拓扑缓存命中时跳过 51 次 WMI 扫描 |
| 稳态 CPU | 隐藏到托盘自动把采样放宽到 3 s；只在数据/输入变化时渲染，不做 60 fps 空转 |
| 卡顿隔离 | UI 线程从不调用 COM；采样线程独占 WMI；界面读 seqlock 快照，驱动挂起不冻结窗口 |
| 安装包 | 单 exe，无需 .NET Desktop Runtime |

详细设计与实测见 [`docs/03-performance.md`](docs/03-performance.md)。

---

## 功能

- **三种模式**：自定义 / 均衡 / G 模式；均衡优先探测 USTT 160，失败回退 151。
- **自定义曲线**：CPU/GPU 独立曲线、静音/均衡/性能预设、拖拽节点、空白加点、右键删点、5 ℃/5% 吸附；点「自定义」即切模式、启用曲线并进入曲线页，节点/预设修改即时生效。两点之间空白处单击加点时，新节点默认落在该温度处的曲线插值上（不改曲线形状，曲线在新节点处转折，可继续拖动）；均衡 / G 模式下曲线页只读显示「固件控制，无软件曲线」，不再显示或编辑自定义曲线，切回自定义后原曲线不丢失。
- **失效保护**：温度阈值、持续/复位时长、传感器连续失败触发；命中强制 G 模式，降温恢复原模式。
- **历史**：7200 点环形缓冲（2 h），5m/30m/2h 视图，峰值保留降采样，CSV 导出。
- **托盘**：自绘菜单（非系统菜单）、托盘图标采用 C# 版风格（大号 CPU 温度 + 底部模式色条，≥85℃ 黄、≥95℃ 红）、悬停提示仍显示 CPU/GPU 温度/RPM/模式、独立自启任务 `TCC-G15-Modern-Rust`、单击显示/激活主窗口、中键循环模式。
- **设置**：主题（跟随系统/浅色/深色）、采样周期、热键录制、开机自启（独立任务 `TCC-G15-Modern-Rust`，绝不触碰 C# 主项目的 `TCC-G15-Modern`）、导入导出、以管理员重启。
- **诊断（只读）**：结论条 + 元信息、4 项遥测快照卡、温度/实测转速遥测曲线（1/5/15 分钟窗口、事件标注、悬停游标）、分项自检（PASS/WARN/FAIL + 实测值 + 判据；只读或缺少数据的项明确标不适用）、事件日志、上下文与可比性、自包含 JSON 报告导出。详见 [`docs/06-diagnostics.md`](docs/06-diagnostics.md)。`--diagnostics` 仍可生成 Markdown 硬件自检报告。
- **CLI**：`--simulate`、`--safe-mode`、`--diagnostics`、`--perf`、`--bench`、`--shot` 等。

---

## 要求

- Windows 10 / 11 x64
- Rust 1.82+（MSVC toolchain）与 Visual Studio Build Tools、Windows 10/11 SDK
  （链接 `d2d1` / `dwrite` / `user32` / `gdiplus` 等系统库；**不下载任何 crate**）
- 读写风扇/模式需要管理员权限；未提权时自动降级为只读

## 构建与运行

```powershell
cd rust

# 调试
cargo build
.\target\debug\tccg15.exe --simulate

# 发布(单文件、LTO、strip)
cargo build --release
.\target\release\tccg15.exe --simulate

# 测试
cargo test --workspace
```

`--simulate` 使用正弦波模拟温度，不需要 Dell 硬件。

---

## 命令行

| 开关 | 作用 |
|---|---|
| `--minimized`, `-m` | 启动后直接驻留托盘 |
| `--simulate`, `--sim` | 模拟后端 |
| `--safe-mode` | 只读：不切模式、不写风扇 |
| `--no-elevate` | 不自动提权 |
| `--perf` | 每 10 s 把 UI 耗时、内存、CPU 写入日志 |
| `--bench <秒>` | 运行指定秒数后退出并记录内存/CPU |
| `--diagnostics` | 只读硬件自检报告（Markdown） |
| `--diagnostics-out <路径>` | 报告文件或目录 |
| `--export-settings <路径>` | 导出配置后退出 |
| `--import-settings <路径>` | 导入配置后启动 |
| `--shot <路径>` / `--shot-all <目录>` | 离屏渲染界面截图（PNG） |
| `--shot-page` / `--shot-theme` | 截图页面 / `dark`、`light` |
| `--smoke` | 启动 3.5 s 后自动退出（端到端冒烟） |
| `--help`, `-h` | 帮助 |

---

## 数据目录

优先级：`TCCG15_DATA_DIR` → `%APPDATA%\TccG15Rust` → `%LOCALAPPDATA%` → `%TEMP%`（逐级写探测）。

| 文件 | 内容 |
|---|---|
| `settings.json` | 配置（原子写、camelCase、中文不转义） |
| `logs/app.log` | 滚动日志（2 MB × 2，逐行 flush） |
| `session.marker` | 运行标记，用于强杀后恢复 |
| `fans.json` | 风扇拓扑缓存，加速二次启动 |

与 C# 版使用**不同目录与互斥体**，可同时运行做 A/B 对照。

---

## 工程结构

```
rust/
├─ crates/
│  ├─ tccg15-win     手写 Win32/COM/WMI/Direct2D/DirectWrite/GDI+ 绑定
│  ├─ tccg15-core    纯逻辑：协议、设备、会话、失效保护、曲线、历史、配置、JSON
│  ├─ tccg15-hw      原生 WMI 通道、NVML、模拟器、只读自检报告
│  ├─ tccg15-app     采样引擎、seqlock、配置存储、日志、自启、热键、单实例
│  ├─ tccg15-ui      Direct2D 渲染器、主题、五个页面、控件
│  └─ tccg15-host    组合根：窗口/消息循环、托盘与弹层、CLI、退出清理
├─ docs/             架构、迁移映射、性能、视觉、验证与截图
├─ build.ps1         发布构建 + ZIP
└─ test.ps1          全量测试
```

依赖方向：`host → ui/app/hw → core → win`，`core` 不含任何 Win32 或 IO。

---

## 验证

```powershell
cargo test --workspace        # 单元测试(协议/曲线/历史/失效保护/会话/配置/JSON/seqlock)
.\target\release\tccg15.exe --simulate --smoke
.\target\release\tccg15.exe --shot-all docs/rust --simulate
```

`docs/05-verification.md` 记录本轮构建、测试、冒烟与基准结果。

---

## 已知限制

- 托盘图标/热键在无 Explorer 的非交互会话中会失败（代码降级并记录日志）。
- 实时 GPU 功耗/占用率尚未接入（NVML 温度通道已通）。
- 自定义曲线编辑内联在「风扇曲线」页，不再弹独立窗口。
- 历史仅内存 2 h，尚未落盘 24 h。
- 安装包与单 exe + ZIP 均已提供（见 `docs/RELEASE_NOTES-v3.0.1.md`）。

## 许可

GPL-3.0，见仓库根 [`LICENSE`](../LICENSE)。本项目是
[AlexIII/tcc-g15](https://github.com/AlexIII/tcc-g15) 的独立重写，与 Dell / Alienware 无隶属关系。
