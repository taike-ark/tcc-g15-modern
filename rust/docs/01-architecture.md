# 01 · 架构

> 目标：在**不使用任何第三方 crate**的前提下，把热控做成一个可测、可回退、性能可验证的原生程序。
> 所有平台调用都在 `tccg15-win` 里手写；其余 crate 不出现 `unsafe` 之外的平台细节。

## 1. 分层

```
tccg15-host ── 组合根:窗口/消息循环、托盘弹层、CLI、退出清理
   ├── tccg15-ui      Direct2D 渲染器 + 主题 + 五个页面 + 控件
   ├── tccg15-app     采样引擎、seqlock、配置/日志/自启/热键/单实例
   └── tccg15-hw      原生 WMI 通道、NVML、模拟器、只读自检
           └── tccg15-core   纯逻辑:协议、设备语义、会话、失效保护、曲线、历史、配置、JSON
                   └── tccg15-win   Win32 / COM / WMI / D2D / DWrite / GDI+ 绑定
```

规则：

1. `tccg15-core` 不引用 Windows、不做文件/线程/时间读取；时间戳一律由宿主传入。
2. `tccg15-ui` 不持有硬件状态；它渲染快照并发出 `Action`。
3. `tccg15-host` 是唯一知道“页面/托盘/窗口/配置/引擎”如何拼装的地方。
4. 所有平台 FFI 的类型与常量集中在 `tccg15-win`，业务层只看到安全封装。

## 2. 线程模型

```
┌──────────────────────────── UI 线程 ────────────────────────────┐
│ Win32 消息循环 → Ui::on_* → Vec<Action> → Host::handle_actions   │
│ 按需渲染:WM_PAINT / 快照消息 / 鼠标移动 / 尺寸变化                 │
│ 只读 seqlock 快照、只读历史(Vec 复用)                             │
└───────────────▲──────────────────────────────┬──────────────────┘
                │ Win32 PostMessage(WM_APP+1)  │ mpsc<EngineCommand>
                │ seqlock 快照                  │ 模式/设置/隐藏/停止
┌───────────────┴──────────────────────────────▼──────────────────┐
│ 硬件线程:独占 COM 公寓 + WMI + NVML                                │
│ 每 tick:读温度/RPM/百分比 → 失效保护 → 写模式/占空比 → 发布快照     │
└───────────────▲─────────────────────────────────────────────────┘
                │ 心跳(AtomicU64)
┌───────────────┴──────────────┐
│ 看门狗线程:>10 s 无心跳 → 标记 stalled + 日志                       │
└──────────────────────────────┘
```

关键性质：

- **UI 线程从不调用 COM**。驱动挂起只会让采样停摆，窗口、托盘、退出仍可用。
- 所有写操作（模式、占空比）都经过同一条硬件线程队列，天然串行，无需 `_gate` 锁。
- 命令与快照分离：UI 通过 `mpsc` 发命令，通过 seqlock 读数据，二者都不阻塞。

## 3. 一次 tick

`ThermalSession::tick(now_ms)`（`tccg15-core/src/session.rs`）：

1. 读 CPU 温度（CPU 风扇的首个关联传感器）。
2. 读 GPU 温度：NVML 优先；连续 2 次 miss 沿用上次有效值；第 3 次起回退 AWCC 传感器（`>0` 才算有效）。
3. 读 CPU/GPU RPM。
4. 读 CPU/GPU 百分比（selector 6；不支持时记忆并跳过后续调用）。
5. 设备可用（`Ok`/`Degraded`）才进入失效保护；不可用分支只设置“待恢复模式”并跳过。
6. 失效保护触发 → 强制 G 模式；复位 → 写回触发前模式。
7. 自定义模式 → 曲线/固定占空比写入，经 200 ms 限流 + 死区 3 + 去重。
8. 发布不可变 `ThermalSnapshot` 到 seqlock；追加历史环形缓冲。
9. 更新诊断（健康度、读写失败计数、USTT 状态、tick 计数）并通知 UI。

`tick` 内不做堆分配（历史缓冲预分配、快照 `Copy`、结果只读）。

## 4. seqlock

`tccg15-app/src/seqlock.rs`：

- 写：`seq += 1`（奇数）→ 写数据 → `seq += 1`（偶数）。
- 读：最多 8 次自旋读取，`start == end` 且为偶数才返回；超时回退到互斥锁保护的最后值。
- 快照固定大小、`Copy`，无字符串字段；错误文本放在低频诊断结构中。

## 5. 原生 WMI

C# 版依赖 `WbemScripting.SWbemLocator` 的 `dynamic`。Rust 版直接绑定原生接口
（`tccg15-win/src/wmi.rs`）：

1. `CoInitializeEx(MTA)` → `CoCreateInstance(CLSID_WbemLocator)`。
2. `ConnectServer(".", "root\\WMI")` + `CoSetProxyBlanket`（Impersonate）。
3. `ExecQuery("SELECT * FROM AWCCWmiMethodFunction")` → 取第一个实例的 `__PATH`。
4. 对 `Thermal_Information` / `GetFanSensors` / `Thermal_Control` 调 `GetMethod`，
   枚举入参签名取得真实参数名（本机为 `arg2`），缓存候选（`arg2/arg/Arg0/Argument`）。
5. 调用：`SpawnInstance` → `Put(name, VT_I4 + CIM_UINT32)` → `ExecMethod(path, method, 0, in, &out)`
   → 读 `argr`/`arg1`/`ReturnValue`（跳过布尔）→ 兜底枚举第一个非布尔整数。
   Dell provider 对 `VT_UI4 + CIM_UINT32` 返回 `0x80041005`，因此按
   `VT_I4/CIM_UINT32 → VT_UI4/CIM_UINT32 → VT_I4/CIM_SINT32` 回退。
6. `0xFFFFFFFF` 与 `0xFFFFFFFE` 都视为“无值”；写成功只认 `0`。

不依赖 IDispatch、不依赖 DLR、不做 `dynamic` 名称解析；vtable 顺序逐条对照
Windows SDK 10.0.26100 的 `wbemcli.h` 编写，并在编译期断言结构大小。

真机验证补充：`GetMethod` 对实例返回 `0x8004101E`，必须回退到类对象；
`WmiChannel` 的 COM 字段必须在 `ComApartment` 之前释放（字段顺序），否则
`CoUninitialize` 后 Release 代理会触发 `0xC0000005`。

## 6. 渲染

`tccg15-ui` 只使用 Direct2D 1.0 + DirectWrite：

- 一个复用的 `ID2D1SolidColorBrush`，每次绘制前 `SetColor`；避免为每个形状建画刷。
- 文本格式按 `(字号, 字重, 对齐, 等宽)` 缓存；UTF-16 缓冲复用。
- 渐变画刷按“颜色签名”缓存，几何端点每次更新。
- 圆弧用 2° 折线近似，规避 `ID2D1GeometrySink::AddArc` 的边界行为，视觉等价。
- 只在需要时渲染：快照 1 Hz、命中项变化/拖动/输入、尺寸变化；静止时 0 帧。
- 离屏模式（`--shot`）使用 `ID2D1DCRenderTarget` + 32bpp DIB，用 GDI+ 编码 PNG。

## 7. Windows 集成

- 无边框窗口：`WS_POPUP | WS_THICKFRAME`，`WM_NCCALCSIZE` 让客户区覆盖全窗，
  `WM_NCHITTEST` 处理四边/四角缩放与标题栏拖动。标题栏按钮（最小化/最大化/关闭）的 DIP 几何由
  `tccg15_ui::title_bar_hit` 统一给出，`WM_NCHITTEST` 用 `window_hit_test` 做 DPI 换算后**按钮区优先**
  于标题拖动与缩放边框（否则高 DPI 下按钮会被 HTCAPTION/HTTOP/HTRIGHT 吃掉点击）。`WM_GETMINMAXINFO` 显式把最大化窗口矩形
  钉到显示器工作区；`WM_NCCALCSIZE` 只有在提案矩形确实覆盖工作区时才把客户区设为工作区
  （拖最大化窗口的上边缘还原时系统可能仍报 `IsZoomed`，此时不能套用工作区坐标）。
- DPI：进程启动时 `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`；
  窗口几何按逻辑像素保存，应用到物理像素并钳制在工作区。
- Win11 圆角：`DwmSetWindowAttribute(33, ROUND)`；深色标题栏：属性 20。
- 托盘：`Shell_NotifyIconW`（v4 回调消息）；图标使用主项目的 `app.ico`，
  由 `build.rs` 调用 `rc.exe` 嵌入为资源 101，窗口类与托盘共享该 HICON。
- 自绘托盘弹层：独立 `WS_POPUP` 窗口，`TopMost + ToolWindow`，失焦/Esc 关闭。
- 热键：`RegisterHotKey` + `MOD_NOREPEAT`；设置页录制。
- 单实例：`Local\TccG15Modern.Rust.Instance`（与 C# 版并存）。
- 自启：写 UTF-16 任务 XML，`schtasks /Create /XML`，`RunLevel=HighestAvailable`；
  任务名为 **`TCC-G15-Modern-Rust`**。C# 主项目的任务 `TCC-G15-Modern` 由 Rust 版
  只读判断、绝不创建/覆盖/删除；安装器本身不创建任何自启项。

## 8. 配置与恢复

- 数据目录写探测：`TCCG15_DATA_DIR` → `%APPDATA%` → `%LOCALAPPDATA%` → `%TEMP%`。
- 设置原子写：`.tmp` → `FlushFileBuffers` → `MoveFileEx`（Rust `sync_all` + `rename`）。
- 读取损坏/缺失不崩：归一化 + issue 日志。
- 运行标记 `session.marker` 在启动时写入、退出时删除；强杀后下次启动先恢复 Balanced
  （引擎启动时写入配置模式，自定义模式首 tick 写配置占空比）。
- 退出：停引擎（恢复 Balanced）→ 注销热键 → 移除托盘 → 清标记 → 保存窗口几何与配置。

## 8.1 只读诊断

- `tccg15-core::diagnostics::build_report` 是纯函数：输入当前快照、历史窗口、设置、设备/通道元信息，输出 `DiagReport`（结论、8 项自检、事件、指标、遥测副本、局限）。
- 诊断过程不调用 WMI、不写模式/占空比/配置；缺失值不插值、不编造，缺数据的检查标「不适用」。
- 宿主只在 Diagnostics 页用当前快照重建报告（`refresh_diag_report`）；`重新运行诊断` = 立即重算，`导出报告` = 写自包含脱敏 JSON。
- 基线/趋势存在数据目录的 `diagnostics-baseline.json`（`DiagBaseline` 纯数据结构 + `compare_with_baseline` 纯函数）；首次 ≥30 样本自动建立，手动可更新；只读诊断不写硬件，只写这个报告/基线文件。详见 `06-diagnostics.md`。

## 9. 已知取舍

| 取舍 | 原因 |
|---|---|
| 曲线编辑器内联在页面，不做独立弹窗 | 减少一个窗口/渲染目标，交互更直接；功能等价 |
| 隐藏到托盘采样放宽到 3 s | 稳态 CPU 的主要来源是 WMI；可见时仍为配置周期 |
| `fans.json` 缓存 + 轻量校验 | 二次启动跳过 51 次 `GetFanSensors` 扫描 |
| 看门狗只标记不杀死线程 | WMI 无原生超时；杀线程不安全，进程退出时直接结束 |
| 托盘/热键失败只降级 | 非交互会话、被占用热键都不应阻止主功能 |
