# 05 · 验证报告

> 本轮验证环境：Dell G15 5510（BIOS 1.43.0，i5-10200H，RTX 3050 Ti Laptop），
> Windows x64，Rust 1.100.1 MSVC，非管理员会话（真实 WMI 写操作未执行）。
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
| 产物 | `target/release/tccg15.exe`，**615,424 B（0.62 MB）** |
| 第三方 crate | **0** |
| 运行时依赖 | 无（系统 DLL：user32/kernel32/ole32/oleaut32/d2d1/dwrite/dwmapi/shell32/gdiplus/comdlg32/psapi/winmm） |

## 2. 测试

```powershell
cargo test --workspace
```

| crate | 测试数 | 结果 |
|---|---:|---|
| tccg15-core | 28 | 全部通过 |
| tccg15-hw | 3 | 全部通过 |
| tccg15-app | 3 | 全部通过 |
| tccg15-win | 1 | 全部通过 |
| 其余 | 0 | — |
| **合计** | **35** | **35/35** |

覆盖：协议位域、返回值语义、设备健康、角色判定、曲线归一化/插值/滞后/预设、
历史环形与降采样、失效保护触发/复位/传感器失败/禁用、会话限流/无风扇、
配置默认/归一化/JSON/旧版迁移、JSON 解析/写入/Unicode、模拟器、自检报告、
配置原子写、风扇缓存、seqlock 并发。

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
| exe 体积 | 0.61 MB |
| 首帧（模拟） | 0.46 s |
| 60 s CPU（模拟，不含 WMI） | **1.06 s / 60.2 s**（1.8% 单核） |
| 稳定 WorkingSet | **57–58 MB** |
| 单帧 UI | 4.8–6.7 ms（WARP/软件渲染会话） |
| 采样 tick | 61 / 60 s |

## 7. 已确认的限制

1. **真实 WMI 未在本轮执行**：会话非管理员，`root\WMI` 拒绝访问。`--diagnostics`
   用模拟通道验证了报告链路；真实签名与协议逻辑按 C# 版行为重实现，仍需管理员真机复测。
2. 托盘图标/热键在无 Explorer 的通知区域中失败，代码降级。
3. `--shot-all` 在 debug 构建下较慢（逐像素捕获 + 无优化），release 下正常。
4. 托盘弹层的点击/失焦行为只在代码层验证，需在真实桌面手工确认。

## 8. 管理员真机复测清单

1. 关闭 C# 版（避免 F17 与数据目录混淆）。
2. 以管理员运行 `tccg15.exe --diagnostics` → 检查风扇 50/51、传感器 1/6、入参名 `arg2`、USTT。
3. `tccg15.exe --perf --bench 60` → 记录真实 WMI 下的 CPU/WS/UI。
4. 手工验证：三模式切换、曲线应用、失效保护触发、托盘图标/弹层、热键、自启、退出恢复 Balanced。
5. 强杀进程后重启 → 应恢复配置模式并写占空比。
