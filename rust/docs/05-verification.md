# 05 · 验证报告

> 验证环境：Dell G15 5510（BIOS 1.43.0，i5-10200H，RTX 3050 Ti Laptop），
> Windows 11 x64，Rust 1.100.1 MSVC。2026-12-13 已补做管理员真机验证（见 §8）；
> 失效保护触发与托盘弹层逐项点击仍需手工确认。
>
> 所有命令均在 `rust/` 目录下执行。

## 1. 构建

```powershell
cargo build --release
```

| 项 | 结果 |
|---|---|
| 编译 | 成功（0 error） |
| 警告 | 少量未使用字段/方法（不阻塞） |
| 产物 | `target/release/tccg15.exe`，**629,760 B（0.63 MB）** |
| 第三方 crate | **0** |
| 运行时依赖 | 无（系统 DLL：user32/kernel32/ole32/oleaut32/d2d1/dwrite/dwmapi/shell32/gdiplus/comdlg32/psapi/winmm） |

## 2. 测试

```powershell
cargo test --workspace
```

| crate | 测试数 | 结果 |
|---|---:|---|
| tccg15-core | 45 | 全部通过 |
| tccg15-hw | 3 | 全部通过 |
| tccg15-app | 7 | 全部通过 |
| tccg15-host | 11 | 全部通过 |
| tccg15-ui | 14 | 全部通过 |
| tccg15-win | 1 | 全部通过 |
| 其余 | 0 | — |
| **合计** | **81** | **81/81** |

覆盖：协议位域、返回值语义、设备健康、角色判定、曲线归一化/插值/滞后/预设、
历史环形与降采样、失效保护触发/复位/传感器失败/禁用、会话限流/无风扇、
配置默认/归一化/JSON/旧版迁移、JSON 解析/写入/Unicode、模拟器、自检报告、
配置原子写、风扇缓存、seqlock 并发、托盘温度图标（单 CPU 大数字、1 度变化重绘、阈值配色、模式色条、三位数）、
曲线非递增（编辑/保存保留原顺序，允许交叉与重复温度；引擎计算时排序去重）、曲线节点命中范围（20px，绘图区顶部再扩 16px）、自定义即启用曲线并实时下发、拖动节点实时同步设置。
2026-12-19 第二批（用户实测反馈，56 → 62）：两点之间空白加点默认取该温度处的线性插值、按温度顺序插入使折线在新节点转折（允许非递增顺序时插在包夹它的两邻居之间）；超出当前温度范围时沿用点击位置的速度；新加节点有 5 px 拖动死区，点击抖动不会把它拖回光标 y；均衡 / G 模式（含失效保护触发的 G 模式）下曲线页只读、不注册编辑命中区、禁止加点/删点/拖动，切回自定义后原曲线恢复。
2026-12-19 热切换时另修：最小化窗口时 `WM_MOVE`/退出保存会把图标化坐标（如 -25600）写进 `windowX/Y`，下次启动被迫改为居中；`save_geometry` 现在跳过 `IsIconic` 的窗口并拒绝越界/塌缩矩形（host 6 → 7 项测试）。热切换采用应用自身退出路径（PostMessage `WM_APP+3`），旧实例恢复 Balanced 成功、`session.marker` 清除后才替换 exe。
2026-12-19 下午（用户实测，63 → 65）：最大化后拖上边缘还原窗口时界面被裁切/跑到屏幕外。修复：`WM_GETMINMAXINFO` 显式把最大化窗口矩形钉到显示器工作区（`maximized_bounds`），避免 `WS_THICKFRAME` 无边框窗口默认最大化外框比屏幕大一圈、Windows 拖边还原时沿用这个超大外框；`WM_NCCALCSIZE` 的“最大化时客户端=工作区”只在提案矩形确实覆盖工作区时才应用（`covers_work_area`），防止还原过渡中 `IsZoomed` 仍为真却套用工作区坐标导致上半部分跑出窗口；`save_geometry` 同时直接检查 `IsZoomed`，避免最大化过程中的 `WM_MOVE` 把最大化矩形当普通几何保存。用独立同名样式窗口的 harness 验证：修复前最大化外框 (-8,-8)-(1928,1088)、拖上边缘后变成 (-8,0)-(1928,1096) 的未最大化窗口且客户端 1936×1096 超出屏幕；修复后最大化窗口矩形=工作区 (0,0)-(1920,1020)，拖动还原后仍在工作区内。
2026-12-19 下午第二批（65 → 74）：只读诊断页 v1。新增 `tccg15-core::diagnostics`（纯函数）：8 项自检（控制通道、传感器活性、风扇转速读数、曲线策略一致性、温度余量，另有 3 项写入型/缺传感器项明确标不适用）、事件提取（模式切换、失效保护阈值穿越、温度读数丢失/恢复、0 RPM、通道/失效保护当前状态）、指标统计、自包含 JSON 导出（schema 1.0，缺失值导出为 null）。宿主在 Diagnostics 页每秒用当前快照+原始历史窗口重建报告；`重新运行诊断` 立即重算并提示；`导出报告` 走保存对话框写 JSON；时间窗口 1/5/15 分钟；`--shot-page diagnostics` 已适配演示报告。测试新增：core 8 项（健康、过热、缺读数、通道/失效保护、曲线一致性、JSON 解析、指标/事件偏移、空窗口）、ui 1 项（诊断窗口驱动历史需求与动作）。
2026-12-19 下午第三批（74 → 78）：① 诊断基线/趋势：`diagnostics-baseline.json`（数据目录，原子替换）保存基线指标与最近 20 条趋势；进入诊断页首次达到 30 个样本时自动建立基线，`设为基线/更新基线` 可手动覆盖（保留趋势）；`重新运行诊断` 追加趋势点（指标相同只刷新时间戳）；报告/导出 JSON 增加 `baseline`（comparable、mismatch、metrics、deviation_pct、summary）与 `trend[]`，上下文卡片显示基线状态。新增 core 3 项（基线往返+偏差数值、趋势去重/上限、损坏基线拒绝）与 ui 1 项（滚轮到底不抖动）。② 修复设置/诊断页滚轮到底部继续下滑的抖动：`scroll_max` 之前用包含当前滚动偏移的内容底部计算（`y - rect.bottom`），下滑后上限反而缩小造成回弹振荡；现改为「内容高度 − 视口高度」，与当前滚动无关，并在滚动后钳制。
2026-12-19 晚间（78 → 81，标题栏按钮修复，随 v3.1.1 发布）：标题栏最小化/最大化/关闭按钮有时点击无响应。根因：`WM_NCHITTEST` 混用了物理像素与 DIP（`buttons_left = rc.right - 3*44` 在 125% DPI 下让最小化按钮左约 2/3 落入 `HTCAPTION` 拖动区；顶部 6 物理像素落 `HTTOP`、关闭按钮最右 6 像素落 `HTRIGHT`，这些区域的点击永远不会进入客户区按钮）。重做：新增共享纯函数 `tccg15_ui::title_bar_hit`（DIP 几何，按钮区优先于标题拖动和缩放边框），渲染命中框与宿主 `WM_NCHITTEST` 同源；按钮改为 46×44 DIP 圆角悬停底、重绘更清晰的三枚图标；宿主新增纯函数 `window_hit_test(point, rc, dpi)` 统一做 DIP 换算和边框/标题判断。新增测试：ui 1 项（title_bar_hit 边界）、host 2 项（125% DPI 下最小化/最大化/关闭按钮各位置均为 HTCLIENT、标题/下方/边框仍正确；96%/150% DPI 几何一致）。

> 2026-12-18 按 `docs/23-项目审计报告.md` 修复后：Rust **56/56**（含 2026-12-19 托盘图标 6 项、曲线非递增/命中 5 项、自定义/实时曲线 2 项），
> C# **133/133**（`dotnet run --project tests/TccG15.Tests -c Release`，0 警告）。
> v3.0.1 Release 是审计前的 36 项版本；当前 `main` 为 **v3.1.1（81/81）**，发布见 `RELEASE_NOTES-v3.1.1.md`。

## 3. 端到端冒烟

```powershell
.\target\release\tccg15.exe --simulate --smoke
```

日志（数据目录 `%TEMP%\TccG15Rust`）：

```
窗口类已注册。
主窗口已创建。
使用模拟硬件通道(--simulate):温度按正弦波生成。
硬件发现:2 个风扇(fan50(CPU) / fan51(GPU)),缓存未命中
Host 初始化完成(渲染器就绪)。
进入消息循环。
首帧渲染完成:458 ms
冒烟测试结束:tick=5 渲染器=true 页面=Overview ws=57MB cpu=359ms 运行=3750ms
收到 WM_DESTROY,开始退出。
采样线程已停止。
退出流程完成。
```

结论：窗口、D2D HWND 渲染目标、消息循环、采样线程、托盘初始化路径、退出清理全部走通。

> 本会话中托盘图标添加与 F17 热键注册失败：前者因为无 Explorer 通知区域，
> 后者因为 C# 版正在运行并占用了 F17。两者都按设计降级并写日志，不影响主功能。

## 4. 截图（离屏渲染）

```powershell
.\target\release\tccg15.exe --shot-all docs --simulate
```

生成 12 张 2160 × 1350（144 DPI）PNG：

- `shot-overview-{dark,light}.png`
- `shot-curve-{dark,light}.png`
- `shot-history-{dark,light}.png`
- `shot-settings-{dark,light}.png`
- `shot-diagnostics-{dark,light}.png`
- `shot-tray-{dark,light}.png`

每张约 75–145 KB（GDI+ PNG 压缩）。见 `04-visual-system.md`。

## 5. 诊断报告

```powershell
.\target\release\tccg15.exe --diagnostics --simulate
```

生成 `diagnostics-YYYYMMDD-HHmmss.md`（数据目录），内容包含：时间、版本、管理员、
模拟后端、通道错误、方法入参名、往返延迟、风扇表、传感器扫描。只读，不写硬件。

## 6. 性能

详见 `03-performance.md`。摘要：

| 指标 | 结果 |
|---|---|
| exe 体积 | 0.63 MB |
| 首帧（真机） | **0.34–0.53 s** |
| 60 s CPU（真机，含 WMI） | **2.75 s / 60.5 s（-40%）** |
| 稳定 WorkingSet（真机） | **73–76 MB** |
| 首帧（模拟） | 0.46 s |
| 60 s CPU（模拟，不含 WMI） | **1.06 s / 60.2 s**（1.8% 单核） |
| 稳定 WorkingSet | **57–58 MB** |
| 单帧 UI | 4.8–6.7 ms（WARP/软件渲染会话） |
| 采样 tick | 61 / 60 s |

## 7. 已确认的限制

1. **失效保护真实触发未强制**：需要 >95 ℃ 持续 8 s 或断开传感器，风险较高；触发/复位
   逻辑已有单元测试，真机仅验证了“待命”状态显示。
2. 托盘弹层的点击/失焦、热键 F17 实际按键未逐项手工点验（真机已确认图标创建与注册成功）。
3. `--shot-all` 在 debug 构建下较慢（逐像素捕获 + 无优化），release 下正常。
4. 24 h 历史落盘尚未完成；最新安装包见 `RELEASE_NOTES-v3.1.1.md`（按用户安装、不创建自启项），v3.1.0 与更早版本为旧版。
5. 托盘/热键在无 Explorer 或被占用时按设计降级并记录日志。

## 8. 管理员真机验证（2026-12-13）

环境：管理员会话，AWCC WMI 可用，NVML 加载 `NVIDIA GeForce RTX 3050 Ti Laptop GPU`；
C# 版已退出，F17 空闲。

### 8.1 只读自检（`--diagnostics`）

| 项 | 结果 |
|---|---|
| 管理员 / 通道 | **是 / 已打开** |
| 读取 / 写入 / 失败 | **101 / 0 / 0** |
| 入参名 | `Thermal_Information`、`GetFanSensors`、`Thermal_Control` 均为 **`arg2`** |
| 往返延迟 | **29.47 ms**（Thermal）/ **42.22 ms**（FanSensors） |
| 风扇 | 50(CPU, Sensor, [1])、51(GPU, Sensor, [6]) |
| 传感器 | 2/48；1 = 88 ℃，6 = 23 ℃ |
| USTT 平衡补丁 | 只读模式未探测（GUI 实测 `Some(true)`） |

### 8.2 完整 GUI（`--perf --bench 60`，G 模式）

- 首帧 **401 ms**；60 tick；WMI 失败 **0**。
- CPU **2.75 s / 60.5 s**；WorkingSet **76 MB**；UI 单帧 5–10 ms。
- NVML 正常；初始 G 模式写入成功；退出恢复 **Balanced 成功**。
- 托盘图标创建成功；**F17 热键注册成功**。
- 真机截图：`shot-real-mode.png`（1920×1080，CPU 83 ℃ / GPU 58 ℃）。

### 8.3 本轮发现并修复

1. **COM 释放顺序**：`WmiChannel` 的 `_apartment` 先于 `connection` 释放，
   `CoUninitialize` 后再 Release 代理 → **0xC0000005**。调整字段顺序修复。
2. **Put 类型不匹配**：Dell provider 对 `VT_UI4 + CIM_UINT32` 返回
   `0x80041005`；必须 `VT_I4 + CIM_UINT32`。已做回退矩阵（先 VT_I4/CIM_UINT32，
   再标准组合），写模式/曲线恢复正常。
3. **GetMethod 实例**：对实例调用 `GetMethod` 返回 `0x8004101E`，回退到类对象
   （原逻辑，已真机确认）。
4. **DPI 未感知**：125% 缩放下进程被 DWM 拉伸，右侧被裁。启动时启用
   Per-Monitor V2；窗口几何改为逻辑像素并在工作区内钳制。
5. **重复强制 tick**：`WM_SIZE` 每次发 `SetHidden`，60 s 跑出 76 tick；改为
   仅在隐藏状态变化时发送。修复后 60 tick。
6. **悬停重绘**：鼠标移动曾每帧重绘；改为仅命中项变化/拖拽/历史页重绘。
7. **旧配置迁移**：`known_folder` 失败时回退 `%APPDATA%`；C# 的 GMode + 曲线
   已成功导入并记录日志。

### 8.4 仍需手工确认

- 失效保护真实触发（>95 ℃/8 s 或传感器失败）。
- 托盘弹层点击/失焦、F17 实际按键、开机自启。
- 强杀进程后重启的占空比恢复。
