# 06 · 只读诊断页（v1）

> 设计依据：`笔记本风扇控件-诊断界面设计.md`（v1，2026-12-19，仓库外）。
> 实现：`tccg15-core::diagnostics`（纯逻辑）+ `tccg15-ui` Diagnostics 页 + `tccg15-host` 的报告构建与导出。

## 1. 只读保证

- 诊断页只读取 **当前快照** 与 **历史环形缓冲窗口**（1 / 5 / 15 分钟，按 500 ms 最快周期预留样本数，不对诊断窗口做峰值降采样）。
- `build_report` 是纯函数；UI 只发 `RunDiagnostics` / `ExportDiagnostics` / `SetDiagWindow` 三个动作，宿主只重算报告、写报告文件，不调用 WMI、不写模式/占空比/配置。
- 当前模式、曲线与失效保护仍由硬件线程按原策略执行。通道统计里的读/写/失败是进程累计计数，不是诊断产生的。
- 缺失值不插值、不编造：图表在 None 处断线，JSON 导出为 `null`，卡片显示 `N/A`。

## 2. 页面结构（从上到下，可滚动）

1. **结论条 + 元信息**：正常 / 警告 / 异常三色圆点 + 一句话归因；右侧「重新运行诊断」「导出报告」；元信息一行显示只读标记、窗口、样本数、配置/中位采样周期、计算耗时、生成时间；第二行显示机型、BIOS、管理员、后端、当前模式、失效保护。
2. **遥测快照 4 卡**：CPU 封装温度（当前值 + 窗口峰值/均值 + 危险线）、GPU 温度、风扇实测转速 CPU/GPU（当前值 + 均值 + 缺失计数）、PWM 占空比（自定义模式显示软件写入值；其他模式显示「固件控制」；反馈占空比恒为 N/A）。
3. **遥测曲线**：CPU/GPU 温度实线（左轴 20–100 ℃）+ CPU/GPU 实测转速细线（右轴自动取 500 RPM 整档）；事件竖虚线；1/5/15 分钟窗口 chips；悬停十字线与三行提示（相对时间+模式、CPU 温度/RPM、GPU 温度/RPM）。
4. **分项自检**：每行状态药丸（通过/警告/异常/不适用）+ 标题 + 实测值 + 显式判据；右上角汇总计数。
5. **基线与诊断趋势**：左侧为基线建立时间/模式/窗口/采样周期、上下文是否一致、6 项指标「基线 → 当前 + 偏差%」；右侧为最近 5 条趋势记录（每条：时间、结论、CPU/GPU 均温与峰值、CPU/GPU 均转速）。右上角「设为基线 / 更新基线」。
6. **事件日志 + 上下文与可比性**：最近 8 条事件（取最新、按时间正序显示，超出提示导出含全部）；上下文 11 行（机型、BIOS/EC、模式、生效曲线、失效保护/通道、GPU 温度源、管理员/后端、风扇拓扑、采样、电源/环温 N/A、基线状态）。
7. **数据局限与可比性**：采样频率/RPM 中值滤波、无反馈占空比/目标 RPM、未采集项、主动测试未执行、只读保证说明、基线可比性提示。

## 3. 自检项与判据

| id | 标题 | 判据 | 状态来源 |
|---|---|---|---|
| `channel_health` | 控制通道与通信质量 | 通道可用（Ok）、采样未停滞、失败 0、管理员 | 失败：通道错误/停滞/Unavailable；警告：Degraded/Unknown、失败>0、非管理员 |
| `sensor_activity` | 传感器连通性与读数活性 | CPU/GPU 温度均有读数、缺失 0、非恒定（≥30 样本） | 失败：窗口无样本或两者全缺；警告：一方全缺、部分缺失、读数恒定 |
| `fan_rpm_readings` | 风扇转速读数 | 已发现风扇有非零 RPM、缺失 0、0 转速 0 | 失败：某角色全程无 RPM；警告：未发现风扇/角色未知/部分缺失或 0 RPM |
| `curve_consistency` | 曲线策略一致性 | 自定义且启用曲线时，\|写入−目标\| ≤ 5% 满量程（0–255） | 仅自定义+启用曲线可评；其他情况不适用（固件控制/固定占空比）；偏差超限或缺失为警告 |
| `thermal_headroom` | 温度余量 / 过热风险 | 峰值低于预警（CPU 85/GPU 72 ℃）、危险（95/85 ℃）且失效保护未触发 | 失败：峰值达危险线或失效保护已触发；警告：达预警线、预警态、无温度读数 |
| `pwm_step_response` | 阶梯 PWM 转速响应 | 30→50→80→100% 阶跃达机型最低 RPM | **不适用**：需要写入 PWM，只读诊断不执行 |
| `pwm_stability` | 恒定 PWM 转速稳定性 | 固定占空比下 σ < 50 RPM（按机型分档） | **不适用**：需要写入 PWM |
| `cooling_efficiency` | 散热效能（稳态 ΔT） | 稳态 ΔT 较同负载基线偏差 < 10% | **不适用**：未采集环境温度/功耗，也未建立基线 |

结论：任一异常 → 异常；否则任一警告 → 警告；否则正常（全部可执行项通过）。摘要给出数量与首个非通过项标题。

## 4. 事件

- 模式切换（Info）
- 温度达到/回落至失效保护阈值（阈值取自设置 `cpu_threshold_c` / `gpu_threshold_c`；Warn/Info）
- 温度读数丢失/恢复（Warn/Info）
- 风扇转速读数为 0/恢复（Critical/Info）
- 当前通道错误、采样停滞、Unavailable/Degraded、失效保护 Tripped/Warning（在最新样本时间戳处，Critical/Warn）

每条带 `at_ms`（单调时间）与 `offset_ms`（相对最新样本，≤0）；上限 200 条（保留最新的）。

## 4.1 基线与趋势（2026-12-19 第二批）

- **存储**：数据目录下 `diagnostics-baseline.json`（宿主负责读写，临时文件 + rename 原子替换）；仓库内逻辑全部在 `tccg15-core::diagnostics`。
- **首次建立**：进入诊断页并首次得到 ≥30 个样本的窗口时自动冻结基线并记下第一趋势点；也可随时点「设为基线 / 更新基线」用当前窗口覆盖基线（保留已有趋势记录）。
- **基线内容**：建立时间、机型、BIOS、模式、生效曲线描述、窗口毫秒、配置采样周期、当时结论；指标 CPU/GPU 均温、CPU/GPU 峰值、CPU/GPU 均转速、样本数。
- **偏差**：`(当前 − 基线) / 基线 × 100%`，按 0.1% 显示；基线值为 0 或缺失时显示 N/A。偏差绝对值 ≥10% 用警告色提示（仅提示，不改变结论状态）。
- **可比性**：机型、BIOS、模式、窗口、配置采样周期任一不同 → `comparable=false` 并列出原因（如「模式不同」），偏差仍显示但标注「仅供参考」。
- **趋势**：每次「重新运行诊断」在已有基线时追加一条趋势点；指标与上一条完全相同则只刷新时间戳不重复追加；最多保留 `TREND_LIMIT = 20` 条（保留最新）。趋势与基线同文件，重启后保留。
- **导出**：报告 JSON 的 `baseline` 对象（`null` 或含 metrics / deviation_pct / comparable / mismatch / summary）与 `trend` 数组；`--shot-page diagnostics` 使用演示基线。
- **边界**：偏差只反映同机同时段观测变化，不是散热效能结论；没有环境温度/负载/功耗归一化，也没有跨天自动定时采样。

## 5. JSON 报告（schema 1.0）

`DiagReport::to_json` 手写输出（零第三方），已由 `json::parse` 回读测试。顶层字段：

- `schema_version`, `generated_at`, `read_only: true`, `eval_ms`
- `window`: id/label/requested_ms/actual_ms/sample_count/configured_sample_period_ms/median_interval_ms/hidden
- `device`: model, bios, ec:null, driver:null, gpu_temperature_source, backend, admin, simulated, safe_mode, app_version
- `context`: mode/mode_label/fail_safe/channel_health/stalled/channel_error/ustt_balanced_works/active_curve/reads/writes/failures/ambient_c/power_source/power_plan/gpu_power(未采集项写 N/A 字符串)/fans[]
- `verdict`: status(code)/label/summary/pass/warn/fail/not_applicable
- `snapshot`: cpu_c/gpu_c/cpu_rpm/gpu_rpm/cpu_fan_speed/gpu_fan_speed/cpu_fan_percent/gpu_fan_percent
- `metrics`: 窗口统计（min/max/avg/缺失/0 转速/模式切换/中位间隔/跨度）
- `checks[]`: id/title/status/status_label/measured/criterion/note
- `events[]`: at_ms/offset_ms/severity/kind/detail
- `telemetry[]`: t_ms（相对首样本）/cpu_c/gpu_c/cpu_rpm/gpu_rpm/mode（全窗口原始样本，缺失为 null）
- `baseline`: `null`（未建立）或 `{ created_at, device_model, bios, mode, mode_label, curve_source, window_ms, sample_period_ms, comparable, mismatch, metrics{...}, deviation_pct{ cpu_avg, gpu_avg, cpu_peak, gpu_peak, cpu_rpm_avg, gpu_rpm_avg }, summary }`
- `trend[]`: `{ at, verdict, cpu_avg, gpu_avg, cpu_peak, gpu_peak, cpu_rpm_avg, gpu_rpm_avg }`
- `limitations[]`: 局限说明

脱敏：不包含用户目录、用户名、路径；只含机型/BIOS/GPU 型号等排障必要信息。

## 6. 交互实现

- 进入 Diagnostics 页：`history_need = diag_window.required_samples()`；宿主 `sync()`（每个快照）重建报告；Navigate 时立即重建一次。
- 窗口 chip：`Action::SetDiagWindow` → 清滚动 → 刷新历史窗口 → 重建报告。
- `Action::RunDiagnostics`：立即重算并 toast「诊断已更新：<结论> · N 通过 / N 警告 / N 异常」。
- `Action::ExportDiagnostics`：保存对话框（默认 `tccg15-diagnostics-YYYYMMDD-HHmmss.json`）→ 写 `to_json()`。
- 鼠标在诊断页移动即重绘（悬停游标）；滚轮滚动（与设置页共用 `on_wheel`）。
- 离线截图：`--shot-page diagnostics`（`shot.rs` 用演示历史/演示健康数据构建报告）。

## 7. 尚未实现（v1 边界）

- 跨会话自动定时采样、按日期/负载筛选的趋势图表（当前趋势是最近 20 条文字记录 + 导出数组）。
- 仅温度/转速均值的偏差，尚无基线偏离度/散热效能 ΔT 的归一化结论。
- 主动阶跃/恒 PWM/散热效能测试（与只读原则冲突，需单独的用户确认与状态恢复保护）。
- 环境温度、供电/电源计划、其他风扇软件、EC/驱动版本采集。
- ≥2 Hz 采样与 RPM 中值滤波（当前沿用引擎配置周期，默认 1 Hz；隐藏时 3 s）。
- 反馈 PWM、目标 RPM；GPU 功耗/占用。
- CSV / HTML 导出与报告的 Markdown 复制；按机型分档的阈值表。
