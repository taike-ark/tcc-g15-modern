# TCC-G15 现代化重构

<p align="left"><img src="docs/icon.png" width="96" alt="TCC-G15 Modern icon"></p>

对 `tcc-g15-installer-1.6.4.exe`(Thermal Control Center for Dell G15 v1.6.4)的**现代化重写**:
方案文档 + 已实现的 .NET 8/WPF 版本(P0–P5 代码与脚本),真机验收待执行。

---

## 一句话结论

原版是一个 **Python 3.12 + PySide6 的 128 MB 常驻托盘小工具**,全部业务逻辑只有 **约 1040 行 Python**(最大的 `AppGUI` 也才 543 行)、硬件接口只有 3 个 WMI 方法。
现代版:**.NET 8 + WPF 原生重写,零第三方包,发布 0.49 MB,深/浅/跟随系统主题,五页导航(概览/风扇曲线/温度历史/设置/诊断),新增风扇曲线、历史趋势、诊断面板、可配置热键**。

---

## 交付物

| 文档 | 内容 |
|---|---|
| [`docs/01-现状与逆向分析.md`](docs/01-现状与逆向分析.md) | 从二进制还原出的模块清单、运行时行为、设置项、15 条现存问题、3 个待真机确认的疑点 |
| [`docs/02-现代化目标架构.md`](docs/02-现代化目标架构.md) | 分层架构、7 条关键决策(ADR)、四个工程的职责、线程/采样模型、构建与发布、测试策略 |
| [`docs/03-UI设计规范.md`](docs/03-UI设计规范.md) | 设计目标、颜色/字体/间距 token、布局、组件规范、动效、可访问性、新旧对比 |
| [`docs/04-新功能设计.md`](docs/04-新功能设计.md) | F1–F11:风扇曲线、历史趋势、浅色主题、诊断面板、热键配置、失效保护升级、配置导入导出、多语言、性能指标 |
| [`docs/05-迁移路线图与验收.md`](docs/05-迁移路线图与验收.md) | P0–P5 阶段、任务拆解、**离线/真机双验收矩阵**、风险登记、回退策略、许可提示 |
| [`docs/06-WMI协议规格.md`](docs/06-WMI协议规格.md) | `root\WMI:AWCCWmiMethodFunction` 的位域编码全表、模式取值、风扇发现算法、C# 落地指引、真机探测脚本 |
| [`docs/07-源码核对与差异.md`](docs/07-源码核对与差异.md) | 逆向结论 vs 上游源码逐项核对:5 处修正、11 条上游缺陷、版本差异、GPLv3 合规 |
| [`docs/08-实现进度与工程决策.md`](docs/08-实现进度与工程决策.md) | 逐阶段进度、32 条工程决策、性能证据、已知偏差 |
| [`docs/09-真机探测指引.md`](docs/09-真机探测指引.md) | 5 分钟只读探针:怎么跑、怎么读报告、对应哪 3 个未知项 |
| [`docs/10-P1硬件层与自检.md`](docs/10-P1硬件层与自检.md) | P1 交付:COM 通道、WMI 抽象、自检报告、只读性证据、已知限制 |
| [`docs/11-交接说明.md`](docs/11-交接说明.md) | 当前进度快照、怎么跑、下一步、工程约定(接手先读这个) |
| [`docs/12-P3P4实现与P5打包.md`](docs/12-P3P4实现与P5打包.md) | 本轮交付:五页 UI/托盘/热键/曲线/历史/诊断、运行数据、打包与限制 |
| [`docs/13-真机探测结果.md`](docs/13-真机探测结果.md) | **真机实测**(G15 5510 / BIOS 1.43.0):WMI 真实签名、风扇 50=CPU/51=GPU、传感器读数、延迟 |
| [`docs/14-项目实现链路与架构.md`](docs/14-项目实现链路与架构.md) | **完整实现链路**:工程结构、一条采样从 WMI 到界面的链路、宿主生命周期、UI/配置/打包链路、扩展指南 |
| [`docs/15-玻璃拟态视觉与动效.md`](docs/15-玻璃拟态视觉与动效.md) | 玻璃拟态:背光亚克力仪表盘、折射/边缘光/反射、弹簧动效、FAB、性能与关闭开关 |
| [`docs/16-自定义曲线弹窗与续接状态.md`](docs/16-自定义曲线弹窗与续接状态.md) | 自定义模式:二级弹窗双曲线、应用语义、验证状态与续接待办 |
| [`docs/17-项目总结.md`](docs/17-项目总结.md) | **项目总览**:目标、架构、功能、真机结论、验证数据、限制与路线 |
| [`docs/18-代码审查与优化建议.md`](docs/18-代码审查与优化建议.md) | **代码审查**:并发/正确性问题与修复记录、启动缓存实测 |
| [`docs/19-项目完整总结清单.md`](docs/19-项目完整总结清单.md) | **完整清单**:交付/功能/修复/验证/运维/发布/限制 |
| [`docs/20-性能优化建议.md`](docs/20-性能优化建议.md) | **性能优化**:玻璃/历史/图表/托盘分析与 3.0 实测 |
| [`docs/21-架构优化建议.md`](docs/21-架构优化建议.md) |
| [`docs/22-代码审查修复记录.md`](docs/22-代码审查修复记录.md) | **审查修复**:桌面报告 20 项的状态、实现与验证 | **架构优化**:门禁/版本/许可证/拆类/依赖矩阵的落地记录 |
| [`docs/mockups/ui-dark.png`](docs/mockups/ui-dark.png) | 方案设计稿(深色,2160×1360) |
| [`docs/mockups/ui-light.png`](docs/mockups/ui-light.png) | 方案设计稿(浅色,2160×1360) |
| [`docs/mockups/shot-overview-dark.png`](docs/mockups/shot-overview-dark.png) | **实际实现快照**(概览/曲线/历史/设置/诊断 × 深/浅,共 10 张) |
| [`_reverse/`](_reverse/) | 逆向证据:PyInstaller 解包、PYZ 提取、11 个模块的反汇编与字符串表 |
| [`_source/`](_source/) | 上游源码(GPLv3,master 标注 1.6.5),用于核对与后续移植对照 |

---

## 设计稿(方案)

深色(点击看原图):

![新 UI 深色设计稿](docs/mockups/ui-dark.png)

浅色:

![新 UI 浅色设计稿](docs/mockups/ui-light.png)

---

## 实现快照(真实离屏渲染,2160×1360)

概览(深色 / 浅色):

![实现概览深色](docs/mockups/shot-overview-dark.png)

![实现概览浅色](docs/mockups/shot-overview-light.png)

其余页面:`shot-curve-dark.png`、`shot-history-dark.png`、`shot-settings-dark.png`、`shot-diagnostics-dark.png`
(以及对应的 `-light` 版本,共 10 张,均在 [`docs/mockups/`](docs/mockups/))。

---

## 实现状态

| 阶段 | 状态 | 说明 |
|---|---|---|
| P0 工程骨架 + 协议层 | ✅ 完成 | `src/` 四工程 + `build/gate.ps1` + 单测全绿,`dotnet build` 0 warning 0 error |
| P1 硬件层(COM 通道/自检/探针) | ✅ 完成 | `ComAwccChannel` + `HardwareProbe` + `tools/probe`;**真机确认**待你执行 |
| P2 采样会话 | ✅ 完成 | `ThermalSession` + 限流/去重 + 不可变快照;1000 tick 零分配 |
| P2 宿主(存储/日志/单实例/自启) | ✅ 完成 | JSON 原子写 + 旧 QSettings 迁移 + 滚动日志 + 互斥体 + 模板化自启任务 |
| P2 采样线程/看门狗/热键/运行标记 | ✅ 完成 | 后台线程 + 卡死检测 + 脏状态恢复 + 可配置热键 |
| P3 UI 外壳与五页 | ✅ 完成 | 自绘标题栏 + 五页导航(概览/曲线/历史/设置/诊断)+ 深浅主题 + 离屏快照 |
| P3 概览页接实时数据 | ✅ 完成 | 快照 → 环/数值/趋势/失效保护状态;降级态与「读不到」文案 |
| P4 新功能 | ✅ 大部分 | 曲线编辑与持久化、历史图与 CSV、诊断页与 CLI 报告、热键修饰键、失效保护可配置 |
| P5 打包 | ✅ 已出包并验证 | `publish.ps1`(0.5 MB)+ Inno Setup 7 `.iss` → `dist\tcc-g15-modern-setup-3.3.1.exe`(2.2 MB);静默安装/卸载各 exit=0 |
| 真机只读探测 | ✅ 完成 | 101 次读 0 失败;修正出参 `argr`/两参数 `ExecMethod_`;风扇 50=CPU、51=GPU(见 13 号文档) |
| 真机写路径验收 B4–B8 | ✅ 完成 | USTT 160 可用;占空比 120≈47%、255≈满速;失效保护 5 s 触发;F17(G 键)热键切换;强杀后恢复 Balanced |
| 显卡温度 | ✅ 已修 | AWCC 在 5510 上恒为 0;新增 NVML 读真实温度(48–50 ℃),失败回退 AWCC;CPU/GPU 型号动态显示 |
| 玻璃拟态 UI | ✅ 完成 | 背景模糊+折射、温度色边缘光、表面反射、弹簧导航/FAB(切页无飞入)、窄窗收栏;设置可关闭玻璃/动效 |

**验证现状**:单测 **130/130**,静态检查 9 项(主题键/内联颜色/code-behind/依赖矩阵/版本一致/IShellHost 契约/采样零 LINQ),
`dotnet build` **0 warning 0 error**,冒烟运行冷启动 597–722 ms 到托盘。详见 [`docs/12`](docs/12-P3P4实现与P5打包.md)。

## 现状 → 目标

| 维度 | 现状(1.6.4) | 目标 |
|---|---|---|
| 技术栈 | Python 3.12 + PySide6 + pywin32 + windows_toasts | .NET 8 + WPF(零第三方 NuGet) |
| 体积 | ≈ 128 MB | ≤ 5 MB |
| 冷启动 | 秒级 | ≤ 400 ms 到托盘 |
| 常驻内存 | 100 MB+ | ≤ 60 MB |
| 界面 | 固定 600 px、单页、仅深色 | 1080×680 可缩放、侧栏五页、深/浅/跟随系统 |
| 趋势 | 只有瞬时值 | 首页 5 分钟曲线 + 历史页(5m/30m/2h,24h 待做) |
| 风扇控制 | 固定占空比滑杆 | 固定占空比(兼容)+ **温控曲线编辑器** |
| 安全 | 失效保护(85/95 ℃、8 s、60 s) | 同左 + 预警态 + 历史标注 + 可配置 |
| 配置 | 注册表(QSettings),无导出 | JSON + 自动迁移 + 导入导出 |
| 诊断 | `print` | 滚动日志 + 诊断页 + 模拟后端 + 安全模式 |

---

## 五分钟速览

1. **它是什么**:Dell G15 的第三方热控替代品。托盘常驻,1 秒采样,读写 ACPI-WMI 的 `AWCCWmiMethodFunction`,控制 CPU/GPU 风扇与三种热模式(自定义 / 均衡 / G 模式)。
2. **它怎么做**:`Thermal_Information` 读温度/转速、`Thermal_Control` 设模式/占空比、`GetFanSensors` 枚举风扇。参数是 32 位位域:`(id << 8) | 选择子`,`(speed << 16) | (fanId << 8) | 2`,模式 `151`/`171`/`0`(另有 `160` 补丁)。**全表在 06 号文档**。
3. **它的问题**:体积、启动、只有深色、无趋势、无曲线、设置存注册表、错误只有 print、热键写死、打包链重。
4. **怎么改**:重写成四层(纯逻辑 / 硬件 / 宿主 / UI),协议层 100% 单测,硬件层用接口隔离 + 模拟后端,UI 重做并加曲线与历史。
5. **怎么验**:协议与状态机离线可验;硬件行为必须在你的 G15 5510 上按 17 项清单打勾(05 号文档 §3.2)。上游源码已核对(07 号文档):协议层逐行一致,另有 5 处细节修正与 11 条上游缺陷清单。

---

## 现在需要你决定 / 提供的

1. **真机验收已基本走完**(只读 + 写路径,见 [`docs/13`](docs/13-真机探测结果.md) §6):剩下 B11 托盘、B12 DPI、B16 睡眠唤醒这类需要人眼/长时间挂机的项。
2. **安装包 GUI 走查**:静默安装/卸载已验证;向导页、旧版并存、卸载保留配置的交互分支建议在干净机器上点一遍。
3. **确认发布形态**:框架依赖(目标机需 .NET 8 Desktop Runtime,0.5 MB)还是联网后做自包含单文件(ADR-003);以及是否按 **GPLv3** 对外分发(见 07 号文档 §7)。
4. **批准构建权限**:沙箱里 `dotnet build` / `dotnet publish` 需要创建命名管道会被拒;请在完整权限的终端里跑,或授权我以完整权限调用。

---

## 目录

```
tcc-g15-modern/
├─ README.md              ← 本文件
├─ docs/                  ← 文档 01–21 + 设计稿 + 实现快照
│  └─ mockups/            ← ui-*.png(方案稿)、shot-*.png(实现快照)
├─ src/                   ← TccG15.Core / Hardware / App / Ui / AppHost(可执行)
├─ tests/TccG15.Tests/    ← 自建测试运行器(130 项,离线可跑)
├─ tools/                 ← probe(真机只读探针)、uishot(离屏快照)
├─ build/                 ← gate.ps1(编译+检查+测试)、check.ps1、publish.ps1、setup.ps1
├─ installer/             ← Inno Setup 脚本
└─ LICENSE / NOTICE.md    ← GPL-3.0 与来源说明(公开仓库必读)
```

## 快速开始

```powershell
Set-ExecutionPolicy -Scope Process Bypass -Force
.\build\gate.ps1 -Run                                   # 单测 129 项 + 静态检查
dotnet build src\TccG15.AppHost\TccG15.AppHost.csproj -c Release   # 需要完整权限
src\TccG15.AppHost\bin\Release\net8.0-windows\TccG15.exe --simulate # 无硬件演示
```
## 下载

- [最新发布（Releases）](https://github.com/taike-ark/tcc-g15-modern/releases/latest)
- 安装版：`tcc-g15-modern-setup-3.3.1.exe`（推荐；安装与运行需管理员）
- 免安装版：`tcc-g15-modern-3.3.1-win-x64.zip`（解压后右键“以管理员身份运行” `TccG15.exe`）

运行环境：Windows 10/11 x64 + .NET 8 Desktop Runtime；安装包与 ZIP 的 SHA256 见对应 Release 页面。
## 许可与来源

- 本项目是 [AlexIII/tcc-g15](https://github.com/AlexIII/tcc-g15)（GPL-3.0）的独立 .NET 8 / WPF 重写版，
  与其作者及 Dell / Alienware 均无隶属关系。
- 以 **GPL-3.0** 发布，全文见 [`LICENSE`](LICENSE)；来源、商标与分发义务见 [`NOTICE.md`](NOTICE.md)。
- 仓库不包含 Dell 专有二进制或反编译产物；`_reverse/`、`_source/` 仅本地保留，已加入 `.gitignore`。
- 分发安装包时请同时提供本仓库源码与许可证（GPLv3 要求）。