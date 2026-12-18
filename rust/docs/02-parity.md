# 02 · C# → Rust 迁移映射与功能对照

> 基线：`csharp-main` 分支（原 `main`）v1.0.0（.NET 8 / WPF，13,709 行 C# + 1,948 行 XAML）。
> 本文件说明哪些行为 1:1 保留、哪些是**有意的实现差异**、哪些尚未迁移。

## 1. 功能对照

| 功能 | C# | Rust | 状态 |
|---|---|---|---|
| 三种热模式 + USTT 160 探测 | `AwccDevice.SetMode` | `devices.rs` 同算法 | ✅ |
| 自定义曲线 / 预设 / 滞后 | `FanCurve` + `CurveEvaluator` | `curve.rs` | ✅ |
| 失效保护三态 + 双触发源 | `FailSafeStateMachine` | `safety.rs` | ✅ |
| 7200 点历史 / 降采样 | `HistoryBuffer` + UI 层 | `history.rs` | ✅ |
| 配置归一化 / 旧 QSettings 迁移 | `SettingsNormalizer` / `Migrator` | `settings.rs` | ✅ |
| 原子配置写 / 导入导出 | `JsonSettingsStore` | `store.rs`（自写 JSON） | ✅ |
| 风扇发现 / 角色判定 / 拓扑缓存 | `FanDiscovery` 等 | `devices.rs` + `fans_cache.rs` | ✅ |
| NVML GPU 温度 | `NvmlGpu` | `nvml.rs`（动态加载） | ✅ |
| 模拟后端 | `SimulatedAwccChannel` | `sim.rs`（含正弦波） | ✅ |
| 只读自检报告 | `HardwareProbe` | `probe.rs`（Markdown 对齐） | ✅ |
| 采样线程 / 看门狗 | `SamplingLoop`/`Watchdog` | `engine.rs` + 心跳线程 | ✅（只标记不重启） |
| 单实例 / 自启 / 热键 | Mutex / schtasks / RegisterHotKey | 同 | ✅（互斥体与任务独立：`TCC-G15Modern.Rust.Instance` / `TCC-G15-Modern-Rust`） |
| 托盘图标 / 气泡 / 菜单 | WinForms + WPF 自绘 | `tray_icon.rs` + 自绘弹层 | ✅ |
| 五页界面 / 深浅主题 / 窗口几何 | WPF + XAML | Direct2D 自绘 | ✅（视觉重做） |
| 玻璃拟态 | `GlassBackdrop`/`GlassSurface` | 移除 | ⛔ 有意移除（性能优先） |
| 全局热键录制 | 设置页 | 设置页 | ✅ |
| CSV / 配置导入导出 | 文件对话框 | 同 | ✅ |
| `--perf` 打点 | 每 10 s | 同（无 GC 字段，增加 tick/渲染耗时） | ✅ |
| `--diagnostics` | 控制台 + 剪贴板 | 文件 + 剪贴板（无控制台时静默） | ✅ |
| 提权重启 | `runas` | 同 | ✅ |

## 2. 类型映射

| C# | Rust |
|---|---|
| `ThermalMode : byte` | `ThermalMode` (`#[repr(u8)]`) |
| `ChannelHealth` / `FailSafeState` / `FanRole` | 同名 `enum` |
| `ThermalSnapshot record struct` | `#[derive(Copy)] struct ThermalSnapshot` |
| `HistorySample record struct` | `#[derive(Copy)] struct HistorySample`（i16/u16 压缩） |
| `TimeSpan` | `u64` 毫秒（单调时钟） |
| `int?` 温度/RPM | `Option<i32>` / `Option<u32>` |
| `IReadOnlyList<T>` | `Vec<T>` / `&[T]` |
| `Dictionary<int, CurveEvaluator>` | `Vec<(u32, CurveEvaluator)>`（≤2 项，无哈希分配） |
| `lock (_sync)` | 单线程所有权；跨线程用 `Mutex` / seqlock |
| `IClock` | 显式 `now_ms: u64` 参数（纯函数、易测） |
| `JsonSerializer` | `json.rs`（递归下降解析 + 漂亮打印） |
| `dynamic` COM | 原生 `IWbemServices` vtable |
| `IShellHost` | `Host::handle_actions(Action)` |
| `Dispatcher.BeginInvoke` | `PostMessage(WM_APP+1)` |
| `NotifyIcon` | `Shell_NotifyIconW` |
| `RenderTargetBitmap` 截图 | `ID2D1DCRenderTarget` + GDI+ PNG |

## 3. 有意的行为差异

| 差异 | 原因 | 影响 |
|---|---|---|
| COM 只在硬件线程持有，无 `_gate` 锁 | 去掉 UI 与 COM 的锁竞争 | 写操作排队而非阻塞；用户动作最多延迟一个 tick |
| 隐藏到托盘采样放宽到 `max(周期, 3 s)` | 稳态 CPU 主要来自 WMI | 托盘提示温度最多延迟 3 s；显示窗口立即恢复 |
| USTT 探测失败在通道恢复后重新探测 | 修复 C# 永久锁死 `false` 的问题 | 临时故障后可恢复 160 |
| Unavailable 时写操作不再消耗探测窗口 | 修复 C# 写操作推迟恢复探测的问题 | 恢复更快 |
| `AwccDevice::last_error` 成功即清空 | 修复 C# 永不清空 | 诊断显示更准确 |
| 曲线编辑器内联，不做独立弹窗 | 少一个窗口/渲染目标；交互更直接 | `CustomCurveWindow` 不存在；功能等价 |
| 视觉语言重做（Thermal Field） | 用户要求的「全新视觉」 | 布局/颜色与 WPF 版不同，信息架构一致 |
| 与 C# 版使用独立数据目录与互斥体 | 并行分支 A/B 对照 | 可同时运行，互不覆盖配置 |
| 没有玻璃/模糊 | 性能优先；C# 默认也已关闭 | 无模糊位图、无 90/250 ms 快照级联 |
| 渲染按需 | 静止时不产生帧 | 悬停/拖动才重绘 |
| `--shot` 离屏渲染 | 视觉回归与文档 | 不依赖桌面会话 |

## 4. CLI 对照

| C# | Rust | 备注 |
|---|---|---|
| `--minimized` | ✅ | |
| `--simulate` | ✅ | Rust 版温度为正弦波 |
| `--safe-mode` | ✅ | |
| `--diagnostics [--diagnostics-out]` | ✅ | 无控制台时只写文件并复制路径 |
| `--export-settings` / `--import-settings` | ✅ | |
| `--no-elevate` | ✅ | |
| `--help` | ✅ | |
| — | `--perf` | C# 也有，Rust 增加首帧/引擎耗时 |
| — | `--bench <秒>` | 新增：自测内存/CPU |
| — | `--shot` / `--shot-all` | 新增：离屏截图 |
| — | `--smoke` | 新增：端到端冒烟 |
| — | `--elevated` | 内部提权标记 |

## 5. 测试对照

C# 的 132 个 `[Fact]` 覆盖协议/设备/发现/角色/失效保护/曲线/配置/历史/会话/热键/通道。
Rust 版当前测试分布：

| 区域 | 数量 | 位置 |
|---|---:|---|
| 协议编码/返回值/模式 | 4 | `core/protocol.rs` |
| 设备健康/数值过滤 | 2 | `core/devices.rs` |
| 角色判定 | 1 | `core/model.rs` |
| 曲线归一化/求值/预设/错误 | 4 | `core/curve.rs` |
| 历史环形/降采样 | 2 | `core/history.rs` |
| 失效保护 | 4 | `core/safety.rs` |
| 会话写入/无风扇/只读 | 3 | `core/session.rs` |
| 配置默认/归一化/JSON/迁移 | 5 | `core/settings.rs` |
| JSON 解析/写入/Unicode | 3 | `core/json.rs` |
| 模拟器 | 2 | `hw/sim.rs` |
| 自检报告 | 1 | `hw/probe.rs` |
| 配置持久化 | 1 | `app/store.rs` |
| 风扇缓存 | 1 | `app/fans_cache.rs` |
| seqlock 并发 | 1 | `app/seqlock.rs` |
| 托盘 HICON 生成 | 1 | `win/shell.rs` |

> 迁移策略：优先覆盖**行为会被硬件验证的**规则（协议、失效保护、曲线、配置、历史），
> 而不是逐条复制 133 个测试名称。完整清单与逐条差异见 `05-verification.md`。

## 6. 尚未迁移

- 24 h 历史落盘。
- GPU 功耗/占用率/显存。
- 高对比度/多语言。
- 自绘曲线弹窗（改为内联）。

安装包（Inno Setup）与卸载脚本已于 v3.0.1 提供，见 `RELEASE_NOTES-v3.0.1.md`。
