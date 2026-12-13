# TCC-G15 Modern · Rust v3.0.0

全量 Rust 重写的并行版本，与 C# `main` 分支并存。零第三方 crate，单 exe，原生
Direct2D 界面；在真实 G15 5510 上完成 WMI 读写、模式/曲线、托盘、热键验证。

## 亮点

- **零第三方 crate**：手写 Win32 / COM / WMI / Direct2D / DirectWrite / GDI+ 绑定，
  无 .NET、无 VC++ 运行时依赖。
- **0.63 MB 单 exe**（C# 版为 0.84 MB ZIP + 60–100 MB 运行时）。
- **真机 60 s：CPU 2.75 s、WorkingSet 76 MB、首帧 0.40 s**；
  C# 基线为 4.61 s / 215 MB / ≈1.9 s。
- 1 Hz 采样 + seqlock 快照；隐藏到托盘放宽到 3 s；按需渲染，静止时 0 帧。
- 全新视觉系统（Thermal Field），五页 + 自绘托盘弹层，深浅主题。
- 原生 WMI：直接 `IWbemServices`，不依赖 IDispatch/dynamic；NVML 动态加载。
- 三模式 + USTT 160、双风扇曲线、失效保护、2 h 历史/CSV、设置迁移、自启、热键、
  单实例、诊断报告、完整 CLI。

## 真机验证（2026-12-13，管理员）

- 通道打开，101 读 / 0 失败；风扇 50(CPU)/51(GPU)，传感器 1/6。
- WMI 往返 29.47 / 42.22 ms；每 tick 3 次调用。
- USTT 平衡补丁 `Some(true)`；G/Balanced 写入成功；退出恢复 Balanced。
- NVML：RTX 3050 Ti Laptop GPU；托盘图标、F17 热键均成功。
- 60 s：60 tick、0 失败、CPU 2750 ms、WS 76 MB、UI 5–10 ms。

## 验证中修复

- COM 接口在 `CoUninitialize` 之后释放导致的 `0xC0000005`（调整字段顺序）。
- Dell provider 的 `Put` 需要 `VT_I4 + CIM_UINT32`（`VT_UI4` 返回 `0x80041005`）。
- 125% DPI 下窗口被位图拉伸/裁切（启用 Per-Monitor V2 + 逻辑几何）。
- `WM_SIZE` 重复强制 tick（76/60s → 60/60s）与悬停每帧重绘。
- C# 配置迁移在 `known_folder` 失败时未回退 `%APPDATA%`。

## 已知限制

- 失效保护“真实触发”（>95 ℃/8 s 或断传感器）未强制验证；逻辑有单元测试。
- 托盘弹层逐项点击、热键实际按键、开机自启、强杀恢复仍需手工确认。
- 未签名 exe，首次运行可能触发 SmartScreen。
- 24 h 历史落盘、安装包未提供。
- 仅验证 Dell G15 5510（i5-10200H / RTX 3050 Ti）；其他 AWCC 机型未测试。

## 安装

1. 解压到任意目录（不要放在受保护目录）。
2. 双击 `tccg15.exe`，UAC 点「是」。
3. 关闭窗口最小化到托盘；F17 默认热键。

数据目录：`%APPDATA%\TccG15Rust`；卸载删除 exe、计划任务 `TCC-G15-Modern-Rust`
和该目录即可。详见压缩包内 `QUICKSTART.md`。

## 校验

见附件 `SHA256SUMS.txt`。构建基于 tag `rust-v3.0.0`（commit 见 Git 历史）。

## 许可证

GPL-3.0，与上游一致；见 `LICENSE` 与 `NOTICE.md`。
