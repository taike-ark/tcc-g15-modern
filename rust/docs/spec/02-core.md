# 02 · Core 行为规格(C# → Rust 1:1 重实现基线)

> 目的:只凭本文件,可以在 Rust 中重建 `TccG15.Core`(以及 `TccG15.App.Settings`)的**可观察行为**,
> 包括所有数值、顺序、边界、中文文案与测试锁定的不变量。不包含 Rust 设计建议。
>
> 源码基线(规格唯一依据):
> `src/TccG15.Core/Session/{ThermalSession,ThermalSnapshot,FanSpeedWriter}.cs`、
> `src/TccG15.Core/Safety/{FailSafeStateMachine,SensorSample}.cs`、
> `src/TccG15.Core/Curve/{FanCurve,CurveEvaluator}.cs`、
> `src/TccG15.Core/History/HistoryBuffer.cs`、
> `src/TccG15.Core/Settings/{AppSettings,SettingsNormalizer,SettingsMigrator,SettingsConversions}.cs`、
> `src/TccG15.Core/Time/IClock.cs`、
> `src/TccG15.App/Settings/{JsonSettingsStore,LegacyQSettingsReader,ThemePreferenceConverter}.cs`、
> `tests/TccG15.Tests/*.cs`(共 132 个 `[Fact]`,本文件 §7 全量列出)。
>
> 关联但不在本文件范围的类型(`AwccDevice`、`AwccArg`、`FanDiscovery`、`FanRoleResolver`、
> `SimulatedAwccChannel` 等)只在与 Core 行为交互处引用其契约。

---

## 0. 共享类型、单位与约定

### 0.1 枚举

| 类型 | 成员与数值 | 说明 |
|---|---|---|
| `ThermalMode : byte` | `Custom=0`, `Quiet=150`, `Balanced=151`, `Performance=152`, `FullSpeed=153`, `UsttBalanced=160`, `UsttPerformance=161`, `UsttCool=162`, `UsttQuiet=163`, `UsttFullSpeed=164`, `UsttBatterySaver=165`, `GMode=171` | 只有 `Custom/Balanced/GMode` 对用户可见(`ThermalModes.UserSelectable`,顺序 = Custom, Balanced, GMode) |
| `ChannelHealth` | `Unknown=0`, `Ok=1`, `Degraded=2`, `Unavailable=3` | `Ok`/`Degraded` = 设备仍可用 |
| `FailSafeState` | `Idle=0`, `Warning=1`, `Tripped=2` | |
| `FailSafeReason` | `None=0`, `Temperature=1`, `SensorFailure=2` | |
| `FanRole` | `Unknown=0`, `Cpu=1`, `Gpu=2` | |
| `FanRoleSource` | `None=0`, `Sensor=1`, `Hint=2`, `Conflict=3` | |
| `FanWriteOutcome` | `Applied=0`, `Coalesced=1`, `Throttled=2`, `Failed=3` | |
| `ThemePreference` | `System=0`, `Light=1`, `Dark=2` | |
| `SettingsIssue` | `readonly record struct SettingsIssue(string Field, string Message)` | 值相等 |

### 0.2 数值约定

- 风扇占空比一律使用**固件单位 0..255**;UI 的百分比由 UI 层自行换算,Core 不换算。
- `CpuFanPercent/GpuFanPercent` 是**硬件回读值**(selector 6),不是命令值。
- 温度单位 ℃,整数。
- 时间一律来自注入的 `IClock.Now`(`TimeSpan`),Core 内部不直接读系统时间/不启动线程。
- 所有 `null` 表示「本次没有有效值」,**绝不伪造 0**;0 ℃ 是合法温度。

### 0.3 时钟

```csharp
public interface IClock { TimeSpan Now { get; } }
public sealed class StopwatchClock : IClock  // Stopwatch 单调时间
public sealed class ManualClock : IClock { TimeSpan Now { get; set; } void Advance(TimeSpan); void AdvanceSeconds(double); }
```

- `StopwatchClock`:构造时 `Stopwatch.StartNew()`,`Now = Elapsed`。
- `ManualClock`:可写 `Now`,测试用;`AdvanceSeconds(8)` 即 `Now += TimeSpan.FromSeconds(8)`。

### 0.4 `SensorSample`

```csharp
readonly record struct SensorSample(int? CpuC, int? GpuC)
{
    bool HasCpu => CpuC.HasValue;
    bool HasGpu => GpuC.HasValue;
    bool HasAnyFailure => !HasCpu || !HasGpu;   // 任一缺失即为失败
    static SensorSample Both(int cpuC, int gpuC);
}
```

### 0.5 `IGpuTemperatureSource`(可选 GPU 温度源)

```csharp
public interface IGpuTemperatureSource { string? Name { get; } int? ReadTemperature(); }
```

- `Name` 仅诊断用,Core 逻辑忽略;`ReadTemperature()` 读不到返回 `null`,不得抛异常。
- 真机背景:Dell G15(RTX 30 系 Laptop)的 AWCC 传感器 6 恒为 0 ℃,故 NVML 优先。

---

## 1. `ThermalSession` — 每个 tick 的完整行为

### 1.1 构造与字段

```csharp
ThermalSession(
    AwccDevice device, IClock clock, IModeController modeController,
    IReadOnlyList<FanDescriptor> fans, FailSafeStateMachine failSafe,
    ThermalSessionOptions? options = null, IGpuTemperatureSource? gpuTemperature = null)
```

- 全部前 5 个参数为 `null` → 抛 `ArgumentNullException`(参数名同参数)。
- `_options = options ?? new ThermalSessionOptions()`。
- `_history = _options.HistoryEnabled ? new HistoryBuffer(_options.HistoryCapacity) : null`。
- `_fanWriter = new FanSpeedWriter(device, clock, _options.FanWriteMinInterval, _options.FanWriteDeadband)`。
- `CpuFan = fans.FirstOrDefault(f => f.Role == FanRole.Cpu)`;`GpuFan` 同理(GPU)。
  - 「第一个」= 列表顺序;没有则为 `null`;角色 `Unknown` 不参与。
- `_curves`:普通 `Dictionary<int, CurveEvaluator>`,初始空。
- `_latest = ThermalSnapshot.Empty`(= `default`)。

只读属性:`CpuFan`, `GpuFan`, `History`(`HistoryBuffer?`), `FailSafe`, `FanWriter`。
线程安全属性(均 `lock (_sync)`):`ConsecutiveErrors`, `LastError`, `RestorePending`, `Latest`。

内部可变状态:

| 字段 | 类型 | 初值 | 语义 |
|---|---|---|---|
| `_curves` | `volatile IReadOnlyDictionary<int, CurveEvaluator>` | 空 | copy-on-write,配置线程整体替换 |
| `_latest` | `ThermalSnapshot` | `Empty` | 最近成功快照 |
| `_restorePending` | `bool` | false | 通道不可用期间有待写回的模式 |
| `_restoreTarget` | `ThermalMode` | `Balanced` | 待写回目标 |
| `_nextRestoreAttempt` | `TimeSpan` | default | 下次允许尝试写回的时刻 |
| `_lastError` | `Exception?` | null | 最近异常 |
| `_sequence` | `long` | 0 | 成功 tick 序号 |
| `_consecutiveErrors` | `int` | 0 | 连续异常 tick 数 |
| `_cpuSpeed` / `_gpuSpeed` | `int` | 0 | Custom 模式固定占空比 |
| `_lastGpuTemp` | `int?` | null | 最近一次 GPU 驱动源有效温度 |
| `_gpuReadMisses` | `int` | 0 | GPU 驱动源连续失败次数 |

### 1.2 公有 API

- `void SetCustomSpeeds(int cpuSpeed, int gpuSpeed)`:分别 `Math.Clamp(v, 0, 255)` 后写入。无事件、无锁。
- `void SetCurve(int fanId, FanCurve? curve)`:
  - 复制现有字典(`new Dictionary<int, CurveEvaluator>(_curves)`);
  - `curve == null` → `Remove(fanId)`;否则 `next[fanId] = new CurveEvaluator(curve)`(initialSpeed=0);
  - 整体赋给 `_curves`(copy-on-write,采样线程只读旧引用)。
  - **只在 `mode == Custom` 时生效**(见 1.6)。
- `ThermalSnapshot Tick()`:见 1.3。**任何异常都被吞掉**(`OutOfMemoryException` 除外),
  计入 `ConsecutiveErrors`,返回 `Latest`,不让采样循环退出。

### 1.3 `Tick()` 精确顺序

> 顺序是规格的一部分。任何一步的读写顺序变化都会改变可观察行为(测试已锁定其中一部分)。

```
try:
 1. cpuTemp   = ReadFanTemperature(CpuFan)
 2. gpuTemp   = ReadGpuTemperature()                        // 见 1.4
 3. cpuRpm    = CpuFan is null ? null : device.ReadFanRpm(CpuFan.FanId)
 4. gpuRpm    = GpuFan is null ? null : device.ReadFanRpm(GpuFan.FanId)
 5. cpuPct    = CpuFan is null ? null : device.ReadFanRpmPercent(CpuFan.FanId)
 6. gpuPct    = GpuFan is null ? null : device.ReadFanRpmPercent(GpuFan.FanId)
 7. mode      = modeController.CurrentMode
 8. usable    = device.Health is Ok or Degraded
 9. if usable:
      a. if _restorePending && clock.Now >= _nextRestoreAttempt:
            if modeController.TryApplyMode(_restoreTarget): _restorePending = false
            else: _nextRestoreAttempt = clock.Now + 5s
      b. fs = failSafe.Tick(new SensorSample(cpuTemp, gpuTemp), mode)
    else:
      a. _restorePending = true; _restoreTarget = modeController.CurrentMode; _nextRestoreAttempt = clock.Now
      b. failSafe.Reset()
      c. fs = new FailSafeDecision(FailSafeState.Idle, false, false, FailSafeReason.None, null)
10. if fs.ShouldTrip:
        if modeController.TryApplyMode(ThermalMode.GMode): mode = GMode
        else: failSafe.CancelTrip()
    else if fs.ShouldRestore && fs.ModeToRestore is ThermalMode restoreTo
            && modeController.TryApplyMode(restoreTo): mode = restoreTo
11. cpuCommanded = _cpuSpeed; gpuCommanded = _gpuSpeed
12. if mode == Custom:
        if CpuFan != null: cpuCommanded = CommandFan(CpuFan, cpuTemp, _cpuSpeed)
        if GpuFan != null: gpuCommanded = CommandFan(GpuFan, gpuTemp, _gpuSpeed)
13. snapshot = new ThermalSnapshot(
        ++_sequence, clock.Now,
        cpuTemp, gpuTemp, cpuRpm, gpuRpm,
        mode, device.Health, failSafe.State,
        CpuFan is null ? null : cpuCommanded,
        GpuFan is null ? null : gpuCommanded,
        cpuPct, gpuPct)
14. if _history != null: _history.Add(new HistorySample(clock.Now, cpuTemp, gpuTemp, cpuRpm, gpuRpm, mode))
15. lock: _latest = snapshot; _consecutiveErrors = 0; _lastError = null
16. return snapshot
catch (ex is not OutOfMemoryException):
   lock: _consecutiveErrors++; _lastError = ex
   return Latest
```

关键顺序事实:

1. **先读温度,再读 RPM,再读百分比**;所有读都在任何写之前。
2. 模式写入只可能发生在第 9a(恢复写回)、10(失效保护触发/复位)步。
3. Custom 占空比写在快照构造之前;百分比是本 tick 写之前的硬件值,所以**下一个 tick** 才能看到本 tick 写入的占空比。
4. `snapshot.Health` 取的是**写操作之后**的 `device.Health`(读时用的是写之前的 `usable`)。
5. `_sequence` 只在成功路径自增;异常路径不递增、不更新 `_latest`。
6. 历史点用第二次 `clock.Now`(与快照 `At` 在真实时钟下可能有极小偏差;ManualClock 下相同)。
7. 历史写入在快照发布之前;历史失败会走异常路径(不发布快照)。
8. 异常可能发生在**部分硬件写入之后**(例如模式已切、风扇写了一半),已产生的硬件效果不回滚。

### 1.4 GPU 温度源:优先级与回退(`ReadGpuTemperature`)

```csharp
const int GpuFallbackAfterMisses = 3;

if (_gpuTemperature is null) return SanitizeAwccGpu(ReadFanTemperature(GpuFan));

int? v = _gpuTemperature.ReadTemperature();
if (v is int t) { _lastGpuTemp = t; _gpuReadMisses = 0; return t; }

_gpuReadMisses++;
if (_gpuReadMisses < 3) return _lastGpuTemp;              // 沿用上次有效值(可能仍是 null)
return SanitizeAwccGpu(ReadFanTemperature(GpuFan));       // 第 3 次失败起回退 AWCC

static int? SanitizeAwccGpu(int? v) => v is int t && t > 0 ? t : null;
```

规则表:

| 条件 | 结果 |
|---|---|
| 未注入 GPU 驱动源 | 直接读 AWCC(GPU 风扇的第一个关联传感器),`>0` 才有效 |
| 驱动源返回非 null | 采用;缓存为 `_lastGpuTemp`;misses 清零 |
| 驱动源返回 null,misses 变为 1 或 2 | 返回 `_lastGpuTemp`(即最近一次有效值;从未成功则 null) |
| 驱动源返回 null,misses ≥ 3 | 每次 tick 回退读 AWCC;`>0` 才有效 |

细节/坑:

- 回退读到的 AWCC 值**不会**写入 `_lastGpuTemp`,也**不会**清零 `_gpuReadMisses`;
  一旦进入回退态,后续每个 tick 都重新读 AWCC,直到驱动源恢复。
- AWCC 的 GPU 值 0 视为「无数据」→ `null`(真机独显断电时传感器 6 恒 0)。
- CPU 温度走 `AwccDevice.ReadTemperature`,其合理性区间是 `-40..150`(0 ℃ 合法);
  GPU 回退额外要求 `> 0`。
- `ReadFanTemperature(fan)`:若 `fan?.PrimarySensorId` 为 null 直接返回 null;
  `PrimarySensorId = SensorIds[0]`(无关联传感器 = null)。
- 测试锁定:驱动源 52 胜过 AWCC 的 48;无驱动源时用 AWCC 48;
  50 → 两次 null 仍为 50 → 第三次 null 且 AWCC 传感器 6 返回 0 → `null`。

### 1.5 失效保护交互

- `device.Health is Ok or Degraded` 才算「设备可用」。`Unknown`(尚未探测)和
  `Unavailable` 都走**不可用分支**:设置恢复待写、`failSafe.Reset()`、返回 Idle 决策。
  这是为了避免非管理员启动时把「读不到」误判成「连续高温」而反复切 G 模式。
- 不可用分支每 tick 都把 `_restoreTarget` 刷新为当前 `modeController.CurrentMode`,
  并把 `_nextRestoreAttempt` 置为当前时刻(等于允许立即尝试)。
- 恢复后(下一 tick 设备可用),如果 `_restorePending` 且 `now >= _nextRestoreAttempt`,
  调用 `TryApplyMode(_restoreTarget)`;成功清 pending;失败则 `next = now + 5s`,下个 tick 不重试。
- 触发:`TryApplyMode(GMode)` 成功才把本地 `mode` 改为 GMode;失败立即 `failSafe.CancelTrip()`,
  让状态机回到 Idle 并按当前时刻重新计时(下一轮高温再次尝试),**不允许 UI 显示已保护但硬件未切**。
- 复位:`fs.ShouldRestore && fs.ModeToRestore != null && TryApplyMode(restoreTo)` 成功才更新 `mode`;
  写失败会被静默忽略(状态机已经把 `_tripped` 清掉,本 tick 之后不会再次尝试恢复)。
- 恢复写回成功时,**不会**把本地 `mode` 改成 `_restoreTarget`;该 tick 快照的 `Mode`
  仍是第 7 步读到的 `modeController.CurrentMode`。通常两者相同;仅当 UI 在两次 tick 之间
  改了模式而 `_restoreTarget` 尚未刷新时会出现一拍不一致。
- 失效保护 tick 的入参是第 7 步的 `mode`(恢复写回之前的值)。

### 1.6 模式写规则(唯一允许写模式的三处)

| 触发 | 目标 | 失败处理 |
|---|---|---|
| 通道恢复且 `_restorePending` 且到达 `_nextRestoreAttempt` | `_restoreTarget` | `_nextRestoreAttempt = now + 5s` |
| `FailSafeDecision.ShouldTrip` | `ThermalMode.GMode` | `failSafe.CancelTrip()` |
| `FailSafeDecision.ShouldRestore` 且 `ModeToRestore != null` | `ModeToRestore` | 忽略(状态机已复位) |

- 其他任何情况**不写模式**(`Tick` 不会周期性重申模式)。
- `ShouldTrip` 与 `ShouldRestore` 在代码中是 if/else-if;状态机实际上不会同一 tick 同时给出两者
  (触发当 tick `_lastHighAt = now`,复位要求 `now - _lastHighAt > ResetDelay`)。

### 1.7 Custom 模式的占空比规则(`CommandFan`)

```csharp
int target = fallbackSpeed;                              // = _cpuSpeed / _gpuSpeed
var curves = _curves;                                    // 读一次引用
if (tempC is int t && curves.TryGetValue(fan.FanId, out var evaluator))
    target = evaluator.Evaluate(t);

FanWriteOutcome outcome = _fanWriter.Write(fan.FanId, target);
return outcome switch {
    Applied              => target,
    Coalesced or Throttled => TryGetLast(fanId, out last) ? last : target,
    _ /* Failed */       => fallbackSpeed,
};
```

规则:

1. 只有在 `mode == Custom` 且风扇存在时才调用。
2. 有曲线 **且** 本 tick 该风扇温度非 null → 用曲线求值;否则用 `SetCustomSpeeds` 的固定值。
3. 曲线按 `FanId` 匹配(`SetCurve(50, …)` 只影响 fan50)。
4. 写入经 `FanSpeedWriter` 限流/死区/去重(§3.5)。
5. 「命令值」回填规则:
   - `Applied` → 本次目标值;
   - `Coalesced`/`Throttled` → 最近一次**真实写成功**的值;没有历史则用本次目标值;
   - `Failed` → 固定占空比(`fallbackSpeed`),而不是曲线值。
6. **非 Custom 模式的坑**:`cpuCommanded` 仍初始化为 `_cpuSpeed`/`_gpuSpeed`,
   且只要风扇存在就会发布到 `snapshot.CpuFanSpeed/GpuFanSpeed`——即使此时没有写任何硬件。
   因此 Balanced/GMode 下快照里的 `CpuFanSpeed` 是「配置的 Custom 固定占空比」,不是实际硬件值。
   (`SetCustomSpeeds` 默认未调用时为 0。)

### 1.8 历史与快照发布

- 历史:`HistoryEnabled == true` 时每成功 tick 追加一个 `HistorySample(At, CpuC, GpuC, CpuRpm, GpuRpm, Mode)`;
  失败 tick 不追加。
- 发布:成功后 `_latest = snapshot`;异常时保留旧 `_latest`(UI 继续显示上一拍)。
- `ConsecutiveErrors` 成功清零;`LastError` 成功清 null。

### 1.9 `ThermalSnapshot`(全部字段)

```csharp
readonly record struct ThermalSnapshot(
    long Sequence,          // 成功 tick 序号,从 1 开始
    TimeSpan At,            // 本 tick 发布时刻
    int? CpuC,              // CPU 温度(AWCC 传感器 1)
    int? GpuC,              // GPU 温度(NVML 优先,否则 AWCC 传感器 6)
    int? CpuRpm,            // CPU 风扇 RPM
    int? GpuRpm,            // GPU 风扇 RPM
    ThermalMode Mode,       // 本 tick 结束时的模式(见写规则)
    ChannelHealth Health,   // 写操作之后的设备健康
    FailSafeState FailSafeState,
    int? CpuFanSpeed,       // 见 1.7 第 6 条(命令值/固定值,不是回读)
    int? GpuFanSpeed,
    int? CpuFanPercent,     // 硬件回读 selector 6
    int? GpuFanPercent)
{
    bool HasTemperatures => CpuC.HasValue && GpuC.HasValue;
    bool IsDeviceUsable => Health is Ok or Degraded;
    static ThermalSnapshot Empty => default;
}
```

`default` 展开:`Sequence=0`、`At=TimeSpan.Zero`、所有可空字段 `null`、
`Mode=Custom`(枚举 0)、`Health=Unknown`、`FailSafeState=Idle`——首 tick 之前或首 tick 抛异常时
`Latest` 就是这份值(注意 `Mode` 是 `Custom` 而不是 `Balanced`)。

### 1.10 `ThermalSessionOptions`(默认值)

| 属性 | 类型 | 默认 |
|---|---|---|
| `SamplePeriod` | `TimeSpan` | 1 s(会话内部不使用,宿主用于采样循环) |
| `FanWriteMinInterval` | `TimeSpan` | 200 ms |
| `FanWriteDeadband` | `int` | 3 |
| `HistoryEnabled` | `bool` | true |
| `HistoryCapacity` | `int` | `HistoryBuffer.DefaultCapacity` = 7200 |

### 1.11 计数器/统计汇总

| 位置 | 计数器 | 语义 |
|---|---|---|
| `ThermalSession` | `_sequence` | 成功 tick 数(快照 `Sequence`) |
| `ThermalSession` | `_consecutiveErrors` | 连续异常 tick;成功清零 |
| `ThermalSession` | `_gpuReadMisses` | GPU 驱动源连续 null 次数 |
| `FanSpeedWriter` | `AppliedCount` | 真正写入硬件成功次数 |
| `FanSpeedWriter` | `SkippedCount` | `Coalesced + Throttled` 总次数 |
| `FailSafeStateMachine` | `_sensorFailureStreak` | 连续「任一温度缺失」tick 数 |
| `AwccDevice` | Reads/Writes/Failures/Health | 通道层统计(见设备规格) |

### 1.12 实现必须保持的不变量

- 通道不可用**不触发**失效保护、不累计传感器失败、不写模式。
- 任何单次异常都不能逃出 `Tick`(除 OOM),且不能阻止下一 tick。
- 1 Hz 稳定状态下 `Tick` 零分配(测试:1000 tick 分配 0 字节)。
- `SetCurve` 与 `Tick` 可并发,无锁、无异常(volatile 引用替换)。
- 没有风扇时:`CpuFanSpeed/CpuRpm` 为 null,不抛异常。

---

## 2. `FailSafeStateMachine`

### 2.1 结构

```csharp
FailSafeStateMachine(IClock clock, FailSafeOptions? options = null)
// clock null → ArgumentNullException
```

字段:`_highSince: TimeSpan?`、`_lastHighAt: TimeSpan = TimeSpan.MinValue`、
`_sensorFailureStreak: int = 0`、`_tripped: bool = false`、`_modeWhenTripped: ThermalMode? = null`、
`_state: FailSafeState = Idle`。所有公开入口共用 `_sync` 锁;**锁内不调用外部代码**。

### 2.2 `FailSafeOptions`(默认值 + 设置层允许范围)

| 属性 | 类型 | 默认 | 设置归一化范围(§5) |
|---|---|---|---|
| `Enabled` | `bool` | true | 无 |
| `CpuThresholdC` | `int` | 95 | 50..100 |
| `GpuThresholdC` | `int` | 85 | 50..95 |
| `TriggerDelay` | `TimeSpan` | 8 s | 3..30 s(`TriggerDelaySeconds`) |
| `ResetDelay` | `TimeSpan` | 60 s | 10..300 s(`ResetDelaySeconds`) |
| `WarningMarginC` | `int` | 3 | 无(设置层不映射,恒为 3) |
| `SensorFailureThreshold` | `int` | 3 | 无(恒为 3) |
| `TripOnSensorFailure` | `bool` | true | 无 |

> `FailSafeOptions` 本身不做范围校验;`SettingsConversions.ToFailSafeOptions` 不传
> `WarningMarginC`/`SensorFailureThreshold`,所以永远是默认 3/3。

### 2.3 `FailSafeDecision`

```csharp
readonly record struct FailSafeDecision(
    FailSafeState State, bool ShouldTrip, bool ShouldRestore,
    FailSafeReason Reason, ThermalMode? ModeToRestore)
{ bool IsActionable => ShouldTrip || ShouldRestore; }
```

### 2.4 `Tick(sample, currentMode)` 精确算法

```
now = clock.Now
if sample.HasAnyFailure: _sensorFailureStreak++  else: _sensorFailureStreak = 0

cpuHigh = sample.CpuC is int c && c >= CpuThresholdC
gpuHigh = sample.GpuC is int g && g >= GpuThresholdC
sensorFailureHigh = TripOnSensorFailure && _sensorFailureStreak >= SensorFailureThreshold
high = cpuHigh || gpuHigh || sensorFailureHigh

if high: _lastHighAt = now; _highSince ??= now
else:    _highSince = null

shouldTrip = false
if Enabled && !_tripped && high && _highSince is TimeSpan since && (now - since) > TriggerDelay:
    _tripped = true
    _modeWhenTripped = (currentMode == GMode) ? null : currentMode
    shouldTrip = true

shouldRestore = false
restoreTo = shouldTrip ? _modeWhenTripped : null
if _tripped && _lastHighAt != TimeSpan.MinValue && (now - _lastHighAt) > ResetDelay:
    _tripped = false
    shouldRestore = true
    restoreTo = _modeWhenTripped
    _modeWhenTripped = null

_state = _tripped ? Tripped : IsWarning(sample) ? Warning : Idle

reason = shouldTrip
   ? (sensorFailureHigh && !cpuHigh && !gpuHigh ? SensorFailure : Temperature)
   : None

return (state, shouldTrip, shouldRestore, reason, restoreTo)
```

`IsWarning(sample)`(仅在未 tripped 时):

```
cpuWarnAt = CpuThresholdC - WarningMarginC      // 默认 92
gpuWarnAt = GpuThresholdC - WarningMarginC      // 默认 82
return (CpuC is int c && c >= cpuWarnAt) || (GpuC is int g && g >= gpuWarnAt)
```

### 2.5 状态、阈值与计时规则

- 阈值比较是**包含** `>=`:CPU 95、GPU 85 即算高。
- 触发延迟是**严格大于**:从第一次 high 起计,`elapsed > TriggerDelay` 才触发。
  - 默认 8 s:正好 8.000 s 不触发;8.15 s 触发(测试锁定)。
- 复位延迟是**严格大于**:从**最后一次** high 读数起计,`now - _lastHighAt > ResetDelay` 才复位。
  - 默认 60 s:30 s 不复位,61 s 复位。
- `_highSince` 在 high 期间不重置;任何一次正常读数(`high=false`)都会清空它,
  下次 high 重新起算(测试 `DroppingBelowThresholdResetsTimer`)。
- 传感器失败触发:任一温度缺失 → streak++;两个都有 → 清零。
  - 连续 `SensorFailureThreshold`(3)次缺失才算 `sensorFailureHigh`,之后与高温一样走 8 s 延迟。
  - `TripOnSensorFailure=false` 时传感器失败永不触发。
  - 单次/间隔性缺失不会触发(测试 `SingleMissingReadingDoesNotTrip`)。
- `Reason` 只在 `ShouldTrip=true` 时非 None;若同时有温度高,优先 `Temperature`。
- `Warning` 与 `Enabled` 无关:禁用状态下仍可进入 Warning(测试 `DisabledMachineNeverTrips` 期望 Warning)。
- `Warning` 不看传感器失败;缺失温度本身不会产生 Warning。
- 触发时 `currentMode == GMode` → `ModeToRestore = null`(没有可恢复目标);
  否则记录触发前模式。
- 复位发生在同一 tick 内:返回 `State=Idle`、`ShouldRestore=true`、`ModeToRestore=触发前模式`
  (可能为 null → 调用方不做事)。

### 2.6 公开操作与复位语义

| 方法 | 行为 |
|---|---|
| `Configure(options)` | null → `ArgumentNullException`;替换 options 并**完整复位**(`ResetLocked`) |
| `SetEnabled(bool)` | 复制当前 options,只改 `Enabled`;然后**完整复位** |
| `NotifyUserModeChanged(mode)` | 参数被忽略;仅当 `_tripped` 时把 `_modeWhenTripped = null`(**取消待恢复目标**) |
| `Reset()` | `ResetLocked()`(完整复位) |
| `CancelTrip()` | 未 tripped 直接返回;否则 `_tripped=false`、`_modeWhenTripped=null`、`_sensorFailureStreak=0`、`_highSince = Enabled ? now : null`、`_lastHighAt = now`、`_state=Idle` |

`ResetLocked()`:`_highSince=null`、`_lastHighAt=TimeSpan.MinValue`、`_sensorFailureStreak=0`、
`_tripped=false`、`_modeWhenTripped=null`、`_state=Idle`。

### 2.7 `TimeUntilTrip`

- `_tripped || _highSince is null` → `null`。
- 否则 `remaining = TriggerDelay - (clock.Now - _highSince)`;`remaining > 0 ? remaining : 0`。
- 默认在第一次 high 后恰好剩余 8 s;3 s 后剩余 5 s(测试取整断言 5)。

### 2.8 什么会取消「待恢复模式」

1. `NotifyUserModeChanged(...)` 在 tripped 期间调用 → `_modeWhenTripped = null`
   (应复位但 `ModeToRestore=null`,调用方不写模式)。
2. `CancelTrip()` → 清 `_modeWhenTripped`。
3. `Reset()` / `Configure()` / `SetEnabled()` → 清 `_modeWhenTripped`。
4. 复位真正发生(`ShouldRestore=true`)时,读取后立即清空。

注意:**用户手动改模式不会解除已触发的保护**(仍处于 G 模式、仍 tripped),只取消“以后恢复”的承诺。

### 2.9 线程模型

- `Tick` 由采样线程调用;`Configure/SetEnabled/NotifyUserModeChanged/CancelTrip/Reset` 由 UI 线程调用。
- 所有入口(含 `State/Options/ModeWhenTripped/TimeUntilTrip` getter)加同一把锁。
- 锁内只有纯计算;不回调外部代码。

---

## 3. 曲线与风扇写入

### 3.1 `FanCurve`

```csharp
readonly record struct CurvePoint(int TempC, int Speed);   // Speed 为固件单位 0..255

const int TempMinC = 20; const int TempMaxC = 105;
const int SpeedMin = 0;  const int SpeedMax = 255;
```

构造:

```csharp
FanCurve(string name, IReadOnlyList<CurvePoint> points,
         int hysteresisC = 3, int minSpeed = SpeedMin, int maxSpeed = SpeedMax)
```

- `Name = name`(不校验 null)。
- `Points = Normalize(points)`(见 3.2;**不抛异常**,非法点被夹取)。
- `HysteresisC = Math.Clamp(hysteresisC, 0, 15)`。
- `lo = clamp(minSpeed,0,255)`,`hi = clamp(maxSpeed,0,255)`;
  `(MinSpeed, MaxSpeed) = lo <= hi ? (lo, hi) : (hi, lo)`(允许反序,自动交换)。

属性:`Name`, `Points`, `HysteresisC`, `MinSpeed`, `MaxSpeed`。

### 3.2 `Normalize`

```
points null 或空 → 空数组
对每个点:TempC = clamp(t, 20, 105);Speed = clamp(s, 0, 255)
按 TempC 升序排序
去重:相邻同温度时,用后出现的点替换前一个(保留后者的速度)
```

测试:`[(70,120),(40,10),(70,130)]` → 2 点:`(40,10)`,`(70,130)`。
注意:排序使用 `List.Sort`(同温度相对顺序不保证稳定),去重规则是「扫描序列中后者覆盖前者」。

### 3.3 `Validate`(静态,返回人类可读错误或 null)

签名:`string? Validate(IReadOnlyList<CurvePoint> points, int minSpeed = 0, int maxSpeed = 255)`

按顺序检查:

| 条件 | 返回文案(逐字) |
|---|---|
| `points is null || Count < 2` | `曲线至少需要 2 个节点。` |
| 任一点 `TempC < 20 || TempC > 105` | `温度 {p.TempC} ℃ 超出范围 20..105。` |
| 任一点 `Speed < 0 || Speed > 255` | `转速 {p.Speed} 超出 0..255。` |
| 任一点 `Speed < minSpeed || Speed > maxSpeed` | `转速 {p.Speed} 超出允许区间 {minSpeed}..{maxSpeed}。` |
| 任一点 `TempC <= previousTemp`(非严格递增) | `温度必须严格递增。` |
| 全部通过 | `null` |

每次检查都立即返回第一个错误;`previousTemp` 初值 `int.MinValue`。
注意:温度范围检查在速度检查之前;`minSpeed/maxSpeed` 默认 0/255,因此默认调用时第 4 条不触发。

### 3.4 `CurveEvaluator`

```csharp
CurveEvaluator(FanCurve curve, int initialSpeed = 0)
// curve null → ArgumentNullException
_lastSpeed = clamp(initialSpeed, curve.MinSpeed, curve.MaxSpeed)
_lastTemp  = null
```

`Evaluate(int tempC)`:

```
target = Interpolate(tempC)
if target >= _lastSpeed: _lastSpeed = target; _lastTemp = tempC; return _lastSpeed
if _lastTemp is int prev && tempC > prev - curve.HysteresisC: return _lastSpeed   // 保持,不更新
_lastSpeed = target; _lastTemp = tempC; return _lastSpeed
```

- 升速(含相等)**立即生效**并记录当前温度。
- 降速只有在 `tempC <= _lastTemp - HysteresisC` 时才执行(严格 `>` 判断保持)。
  - 默认滞后 3 ℃:`70℃→150` 后,69/68 ℃ 仍 150;66 ℃ 才降到 130。
  - 降到 66 后 `_lastTemp=66`;继续 60 → 100;45 → 25。

`Interpolate(int tempC)`(纯函数,不改状态):

```
pts = curve.Points
pts.Count == 0                        → curve.MinSpeed
tempC <= pts[0].TempC                 → clamp(pts[0].Speed)
tempC >= pts[^1].TempC                → clamp(pts[^1].Speed)
for i in 1..Count-1:
    lo = pts[i-1]; hi = pts[i]
    if tempC > hi.TempC: continue
    span = hi.TempC - lo.TempC
    if span <= 0: return clamp(hi.Speed)
    t = (tempC - lo.TempC) / (double)span
    value = lo.Speed + (hi.Speed - lo.Speed) * t
    return clamp(round(value, AwayFromZero))
return clamp(pts[^1].Speed)
```

- 舍入:远离零(`MidpointRounding.AwayFromZero`);结果为整数。
- 输出永远夹在 `[MinSpeed, MaxSpeed]` 内。

### 3.5 预设曲线(`CurveEvaluator.Presets`)

所有预设 `hysteresisC=3`、`minSpeed=0`、`maxSpeed=255`,点均为 `(TempC, Speed)`:

| 名称(逐字) | 点 |
|---|---|
| `静音`(`Quiet`) | (40,0) (55,40) (70,110) (80,170) (90,230) (95,255) |
| `均衡`(`Balanced`) | (40,40) (55,90) (70,150) (80,200) (90,240) (95,255) |
| `性能`(`Performance`) | (40,120) (50,160) (65,200) (75,230) (85,255) (95,255) |

不变量:全部通过 `Validate`;在 30..99 ℃ 区间逐度求值单调不减。

### 3.6 `FanSpeedWriter`

```csharp
FanSpeedWriter(AwccDevice device, IClock clock, TimeSpan minInterval, int deadband = 3)
// device/clock null → ArgumentNullException
_minInterval = minInterval < 0 ? 0 : minInterval
_deadband = Math.Max(0, deadband)
_lastWrite: Dictionary<int, (TimeSpan At, int Speed)>
AppliedCount, SkippedCount   // 只读计数
```

`Write(int fanId, int speed)` 精确逻辑:

```
now = clock.Now
if _lastWrite.TryGetValue(fanId, out prev):
    if Math.Abs(prev.Speed - speed) < _deadband:
        SkippedCount++; return Coalesced
    if (now - prev.At) < _minInterval:
        SkippedCount++; return Throttled
if !device.SetFanSpeed(fanId, speed): return Failed        // 不计数、不更新 last
_lastWrite[fanId] = (now, speed); AppliedCount++; return Applied
```

- 去重优先于限流:差值小于死区(默认 3,即 0/1/2)直接 `Coalesced`。
- 差值 ≥ 死区但距上次真实写不足 `minInterval`(默认 200 ms)→ `Throttled`。
- 一次写入失败**不会**记住目标值,后续同值仍会重试。
- `TryGetLast(fanId, out speed)`:没有记录返回 false、`speed=0`。
- `Forget(fanId)`:删除记录(不改计数)。
- `SkippedCount` 同时统计 Coalesced 与 Throttled。
- 线程安全:无锁(设计为采样线程独占)。

### 3.7 `ThermalSession.CommandFan` 与 `FanSpeedWriter` 的组合

见 §1.7。测试锁定的数值序列(Custom, speeds 100/100,两个风扇):

1. tick@0 ms:两个风扇首次写入 → `AppliedCount += 2`,fan50=100,fan51=100。
2. +50 ms,值不变(tick 读到的仍是 100)→ `Coalesced`,AppliedCount 不变。
3. 改为 200/200,+50 ms(距上次真实写 100 ms < 200)→ `Throttled`,不变。
4. 再 +200 ms(距上次 300 ms ≥ 200)→ 两个 `Applied`,`AppliedCount += 2`,fan50=200。

### 3.8 宿主对曲线的装配契约(已验证)

- 仅对 `Role` 为 `Cpu`/`Gpu` 的风扇调用 `SetCurve`;`Unknown` 不挂曲线。
- `settings.CurveEnabled == false` → 对所有 CPU/GPU 风扇 `SetCurve(fanId, null)`(回退固定占空比)。
- `CurveEnabled == true` → `SettingsConversions.ForRole(settings, role)` 得到曲线后 `SetCurve`。
- 创建会话后调用 `SetCustomSpeeds(settings.CpuFanSpeed, settings.GpuFanSpeed)`。
- 进入 Custom 模式但 `CurveEnabled == false` 时,宿主会把设置改为 `CurveEnabled = true`
  (即 Custom 模式默认使用曲线,除非用户显式关闭)。

### 3.9 `SettingsConversions`(曲线/失效保护转换)

- `FanCurve PresetCurve(string? name)`:
  - `"静音"` → `Quiet`;`"性能"` → `Performance`;**其他一切(含 null/未知/`"均衡"`)** → `Balanced`。
- `FanCurve ForRole(AppSettings settings, FanRole role)`:
  - `role == Cpu` 取 `settings.CpuCurve`,否则取 `settings.GpuCurve`;
  - `points == null || Count < 2` → `PresetCurve(settings.CurvePreset)`;
  - 否则映射为 `CurvePoint[]` 并 `new FanCurve(role == Cpu ? "CPU 自定义" : "GPU 自定义", mapped)`
    (hysteresis 默认 3、min 0、max 255)。
- `IReadOnlyList<CurvePointSetting> ToPoints(FanCurve curve)`:`curve.Points` 逐点复制;
  `curve null` → `ArgumentNullException`。
- `FailSafeOptions ToFailSafeOptions(AppSettings settings)`:
  - `Enabled = FailSafeEnabled`;
  - `CpuThresholdC/GpuThresholdC` 直传;
  - `TriggerDelay = TimeSpan.FromSeconds(TriggerDelaySeconds)`;
  - `ResetDelay = TimeSpan.FromSeconds(ResetDelaySeconds)`;
  - `TripOnSensorFailure` 直传;
  - `WarningMarginC`、`SensorFailureThreshold` 不赋值(默认 3/3)。

---

## 4. `HistoryBuffer`

### 4.1 结构与容量

```csharp
readonly record struct HistorySample(
    TimeSpan At, int? CpuC, int? GpuC, int? CpuRpm, int? GpuRpm, ThermalMode Mode);

const int DefaultCapacity = 7200;   // 1 Hz × 2 h
HistoryBuffer(int capacity = DefaultCapacity)
// capacity <= 0 → ArgumentOutOfRangeException(paramName "capacity", actualValue capacity,
//                                            message "capacity must be positive.")
```

字段:`HistorySample[] _items`(定长)、`int _head`(下一个写入位置)、`int _count`;
私有 `object _sync`。容量 = `_items.Length`。

### 4.2 环形索引

- `Add(in HistorySample)`(加锁):
  ```
  _items[_head] = sample
  _head = (_head + 1) % _items.Length
  if _count < _items.Length: _count++
  ```
  满容量后每 tick 只移动下标,零分配。
- `TryGetLatest(out sample)`:空 → false;`index = (_head - 1 + len) % len`。
- `Clear()`:`_head=0; _count=0`(不擦除数组元素)。
- `Count`、`Clear`、`Add`、`Enumerate`、`TryGetLatest`、`Recent` 均加锁。

### 4.3 `Recent(int max)`(时间升序,最旧→最新)

```
if max <= 0 || _count == 0: return empty
take = min(max, _count)
first = (_head - take + len*2) % len      // 多乘 2 防负数(实际 head>=0 时不需要)
result[i] = _items[(first + i) % len]
```

- `Enumerate()` = `RecentLocked(_count)` 的快照数组。
- 测试:容量 5、写入 8 个(0..7 的值)后 `Recent(3)` = 值 5,6,7;
  `Recent(50)` 在只有 2 点时返回 2 点;空缓冲 `Recent(10)` 为空;`Recent(0)` 为空。

### 4.4 `Downsample(TimeSpan bucket, TimeSpan now)`

签名与语义:

- `bucket <= TimeSpan.Zero || Count == 0` → 空数组。
- `now` 参数**未使用**(`_ = now`);没有任何「按 now 对齐/裁剪」行为。
- 先 `Recent(int.MaxValue)` 取全量快照(一次加锁),再在本地遍历。

算法(逐字语义):

```
bucketStart = TimeSpan.MinValue   // 哨兵
bucketTime  = default
sums/counts: cpu,gpu,cpuRpm,gpuRpm;mode = Balanced

foreach s in snapshot:
    slot = TimeSpan.FromTicks(s.At.Ticks - (s.At.Ticks % bucket.Ticks))
    if bucketStart == TimeSpan.MinValue || slot != bucketStart:
        if cpuN>0 || gpuN>0 || cpuRpmN>0 || gpuRpmN>0 || result.Count > 0:
            result.Add(HistorySample(
                bucketTime,
                cpuN>0 ? cpuSum/cpuN : null,
                gpuN>0 ? gpuSum/gpuN : null,
                cpuRpmN>0 ? cpuRpmSum/cpuRpmN : null,
                gpuRpmN>0 ? gpuRpmSum/gpuRpmN : null,
                mode))
        bucketStart = slot
        bucketTime  = s.At          // 桶时间为桶内第一个样本的时间,不是 slot 起点
        reset counters
    mode = s.Mode                    // 桶内最后一个样本的模式
    accumulate non-null values

if cpuN>0 || gpuN>0:                 // 最后一个桶的条件比中间桶更严
    result.Add(HistorySample(bucketTime, cpuAvg, gpuAvg, cpuRpmAvg, gpuRpmAvg, mode))
```

要点:

1. 聚合是**整数平均**(向下取整),缺失值跳过(null 不参与、不按 0 计)。
2. `bucketTime` = 该桶**第一个样本**的 `At`(测试只断言平均值)。
3. 桶内 `Mode` = 最后一条样本的模式;空桶保留前值。中间桶只要已有输出(`result.Count>0`)
   即便本桶温度/RPM 全缺失也会 flush 出全 null 记录;但**最后一个桶**只在
   `cpuN>0 || gpuN>0`(至少一个温度)时才输出,RPM-only 的末桶被丢弃。
4. 中间桶只要 `result.Count>0` 就一定输出(即使该桶温度/RPM 全缺失)。
5. 不排序、不裁剪时间窗口;输入必须已按时间升序(环形缓冲保证)。

测试:`[0s/40℃, 10s/60℃, 59s/50℃, 70s/80℃, 75s/90℃]` + 1 min 桶 →
2 桶:桶0 CPU=50(时间 0s),桶1 CPU=85(时间 70s);缺失 CPU 的样本 → 桶 `CpuC=null`、GPU=45。

### 4.5 汇总/峰值规则(注意:不在 Core `HistoryBuffer` 内)

`HistoryBuffer` 本身**没有** summary/peak API。显示层(`TccG15.Ui.ViewModels`)另有两套规则,
重实现 UI 时需要 1:1 保持:

1. `HistorySampling.TakeWindow(source, window, maxPoints)`:
   - 空/`window<=0`/`maxPoints<=0` → 空;
   - `now = source[^1].At`;保留 `At >= now - window` 的点;
   - 点数 ≤ maxPoints 原样返回,否则调用下面的降采样。
2. `HistorySampling.Downsample(samples, maxPoints)`(保留尖峰):
   - `bucketSize = ceil(samples.Count / (double)maxPoints)`;
   - 每个桶:**温度取桶内最大值(peak)**,RPM 取平均(整数),时间取桶首样本,模式取桶尾样本;
   - 缺失温度 → null。
3. `HistoryViewModel` 展示口径:
   - 三档窗口:5 min / 30 min / 2 h;`RequiredSamples` = 320 / 1900 / 7300;绘图点上限 320;
   - 摘要字符串:`最低 {min}° · 平均 {avg}° · 最高 {max}°`(整数平均);无数据为 `--`;
   - `ShowCpu/ShowGpu` 只影响摘要是否重新计算(两者独立)。

### 4.6 线程安全与分配

- 所有公开操作加同一把锁;`Downsample` 内部通过 `Count` + `Recent` 两次加锁,快照后再计算。
- `Add` 在满容量后零分配(测试:64 容量写满后再 10000 次 = 0 字节)。
- 容量非法在构造时立即失败。

---

## 5. `AppSettings`、归一化、迁移与转换

### 5.1 字段全表

> C# record,所有属性 `init`;JSON 缺字段时保留属性初始值(即下表的默认值)。

| 字段(JSON camelCase) | 类型 | 默认 | 归一化规则 |
|---|---|---|---|
| `SchemaVersion`(`schemaVersion`) | int | `CurrentSchemaVersion = 1` | `<=0` 或 `>1` → 1,记 issue |
| `Mode`(`mode`) | `ThermalMode` | `Balanced` | 非用户可选 → `Balanced`,记 issue |
| `CpuFanSpeed`(`cpuFanSpeed`) | int | 60 | clamp 0..255,记 issue |
| `GpuFanSpeed`(`gpuFanSpeed`) | int | 60 | clamp 0..255,记 issue |
| `FailSafeEnabled`(`failSafeEnabled`) | bool | true | 无 |
| `CpuThresholdC`(`cpuThresholdC`) | int | 95 | clamp 50..100,记 issue |
| `GpuThresholdC`(`gpuThresholdC`) | int | 85 | clamp 50..95,记 issue |
| `TriggerDelaySeconds`(`triggerDelaySeconds`) | int | 8 | clamp 3..30,记 issue |
| `ResetDelaySeconds`(`resetDelaySeconds`) | int | 60 | clamp 10..300,记 issue |
| `TripOnSensorFailure`(`tripOnSensorFailure`) | bool | true | 无 |
| `NotifyOnFailSafe`(`notifyOnFailSafe`) | bool | true | 无 |
| `MinimizeOnClose`(`minimizeOnClose`) | bool? | null | 无 |
| `WindowX`(`windowX`) | int? | null | `<-20000` 或 `>20000` → null,记 issue |
| `WindowY`(`windowY`) | int? | null | 同上 |
| `WindowWidth`(`windowWidth`) | int? | null | `<640` 或 `>7680` → null,记 issue |
| `WindowHeight`(`windowHeight`) | int? | null | `<480` 或 `>4320` → null,记 issue |
| `Theme`(`theme`) | `ThemePreference` | `System` | 归一化不处理;JSON 转换器兜底(§6.5) |
| `SamplePeriodMs`(`samplePeriodMs`) | int | 1000 | clamp 500..5000,记 issue |
| `HistoryEnabled`(`historyEnabled`) | bool | true | 无 |
| `HotKeyVk`(`hotKeyVk`) | int | `0x80`(F17) | `<0x01` 或 `>0xFE` → `0x80`,记 issue |
| `HotKeyModifiers`(`hotKeyModifiers`) | int | 0 | `<0` 或 `>15` → 0,记 issue |
| `HotKeyEnabled`(`hotKeyEnabled`) | bool | true | 无 |
| `GlassEnabled`(`glassEnabled`) | bool | **false** | 无 |
| `MotionEnabled`(`motionEnabled`) | bool | **true** | 无 |
| `CurveEnabled`(`curveEnabled`) | bool | false | 无 |
| `CpuCurve`(`cpuCurve`) | `IReadOnlyList<CurvePointSetting>` | 空数组 | 曲线归一化(§5.3) |
| `GpuCurve`(`gpuCurve`) | 同上 | 空数组 | 同上 |
| `CurvePreset`(`curvePreset`) | string | `"均衡"` | 不在 `{静音,均衡,性能}` → `"均衡"`,记 issue |
| `MigrationSource`(`migrationSource`) | string? | null | 无 |
| `LegacyTaskNoticed`(`legacyTaskNoticed`) | bool | false | 无 |

`CurvePointSetting` 是 `readonly record struct CurvePointSetting(int TempC, int Speed)`
(JSON 字段 `tempC`/`speed`),与 `Curve.CurvePoint` 刻意分离。

其它定义:

```csharp
public interface ISettingsStore { AppSettings Load(); void Save(AppSettings settings); }
public interface ILegacySettingsReader { string? GetString(string key); bool? GetBool(string key); int? GetInt(string key); }
```

### 5.2 常量

```csharp
MinSamplePeriodMs = 500;  MaxSamplePeriodMs = 5000;
MinThresholdC = 50;       MaxCpuThresholdC = 100;  MaxGpuThresholdC = 95;
MinTriggerDelaySeconds = 3;  MaxTriggerDelaySeconds = 30;
MinResetDelaySeconds = 10;   MaxResetDelaySeconds = 300;
CurveTempMinC = 20;       CurveTempMaxC = 105;
CurvePresetNames = ["静音", "均衡", "性能"];   // 索引 1 = 均衡
```

### 5.3 `SettingsNormalizer.Normalize(AppSettings? input)` — 精确顺序

返回值 `SettingsNormalizationResult(AppSettings Settings, IReadOnlyList<SettingsIssue> Issues)`。
每一步都是 `s = s with { ... }`;issue 顺序即下表的执行顺序(测试只断言数量/内容,但顺序影响日志)。

0. `input == null` → issue `(Field="AppSettings", Message="配置为空,已使用默认值。")`,返回默认值。
1. `SchemaVersion <= 0 || > 1` → issue `未知 schema {s.SchemaVersion},按当前版本处理。`;置 1。
2. `!ThermalModes.IsUserSelectable(s.Mode)` → issue `模式 {s.Mode} 不是用户可选值,回退 Balanced。`;置 `Balanced`。
3. `CpuFanSpeed` → clamp 0..255,变化时 issue `转速 {value} 越界,夹取为 {clamped}。`
4. `GpuFanSpeed` → 同上。
5. `CpuThresholdC` → clamp 50..100,变化时 issue `阈值 {value} ℃ 越界,夹取为 {clamped} ℃。`
6. `GpuThresholdC` → clamp 50..95,同上文案。
7. `SamplePeriodMs` 越界(不在 500..5000)→ issue `采样周期 {s.SamplePeriodMs} ms 越界,已夹取。`;clamp。
8. `HotKeyVk` 不在 `0x01..0xFE` → issue `热键 0x{s.HotKeyVk:X2} 非法,回退 F17(0x80)。`(大写十六进制,至少 2 位);置 `0x80`。
9. `HotKeyModifiers` 不在 0..15 → issue `修饰键掩码 {s.HotKeyModifiers} 越界,已清零。`;置 0。
10. `TriggerDelaySeconds` 不在 3..30 → issue `触发时长 {s.TriggerDelaySeconds} s 越界,已夹取。`;clamp。
11. `ResetDelaySeconds` 不在 10..300 → issue `复位延迟 {s.ResetDelaySeconds} s 越界,已夹取。`;clamp。
12. `WindowWidth` 有值且 `<640 || >7680` → issue `窗口宽度 {width} 不合理,改为居中默认。`;置 null。
13. `WindowHeight` 有值且 `<480 || >4320` → issue `窗口高度 {height} 不合理,改为居中默认。`;置 null。
14. `WindowX` 有值且 `<-20000 || >20000` → issue `窗口 X={x} 越界,改为居中。`;置 null。
15. `WindowY` 有值且 `<-20000 || >20000` → issue `窗口 Y={y} 越界,改为居中。`;置 null。
16. `CurvePreset` 不在 `CurvePresetNames` → issue `未知曲线预设 '{s.CurvePreset}',回退 均衡。`;置 `"均衡"`(即 `CurvePresetNames[1]`)。
17. `CpuCurve` 归一化(见下)。
18. `GpuCurve` 归一化。

曲线归一化(`NormalizeCurve`):

```
points null 或空 → 原样返回(不产生 issue)
逐点:temp = clamp(TempC, 20, 105);speed = clamp(Speed, 0, 255)
     任何夹取 → issue (Field=字段名) $"曲线节点 ({p.TempC}℃, {p.Speed}) 越界,已夹取为 ({temp}℃, {speed})。"
按 TempC 升序排序
去重:同温度保留后出现的点(覆盖)
若结果 < 2 点 → issue "曲线少于 2 个节点,已回退预设曲线。";设为空数组
```

- 曲线节点速度只 clamp 0..255,**不**检查 min/max(用户可调范围由 UI 负责)。
- 字段名分别是 `"CpuCurve"`/`"GpuCurve"`(C# `nameof`)。

坑:`NormalizeCurve` 的 issue Field 是属性名;但曲线节点越界的 issue 在 `CpuCurve` 字段名下逐点记录。

### 5.4 迁移:`SettingsMigrator.FromLegacy(ILegacySettingsReader legacy)`

legacy null → `ArgumentNullException`。以 `new AppSettings()` 为起点,逐项读取并记录 `migratedFields`。

| 旧版 QSettings key | 目标字段 | 类型/解析 |
|---|---|---|
| `app/mode` | `Mode` | 字符串,经 `ThermalModes.TryParseLegacy` |
| `app/fan/cpu/speed` | `CpuFanSpeed` | int |
| `app/fan/gpu/speed` | `GpuFanSpeed` | int |
| `app/fan/cpu/threshold_temp` | `CpuThresholdC` | int |
| `app/fan/gpu/threshold_temp` | `GpuThresholdC` | int |
| `app/failsafe_is_on_flag` | `FailSafeEnabled` | bool |
| `app/minimize_on_close_flag` | `MinimizeOnClose` | bool |

读取顺序(影响 issue 顺序):mode → cpu speed → gpu speed → cpu threshold → gpu threshold → failsafe → minimize。

规则:

1. `app/mode`:空/缺失 → 跳过。可识别值(去首尾空白后,区分大小写):
   `"Balanced"`、`"G_Mode"`/`"GMode"`/`"G Mode"`、`"Custom"`。
   未知 → issue `(KeyMode, $"无法识别的模式 '{modeText}',保留默认 {defaults.Mode}。")`,**不计数**。
   注意 `"Turbo"` 等**不会**回退到默认并计数,只是保留默认 + issue。
2. 4 个 int 键:缺失 → 跳过;**负数** → issue `(key, $"负值 {v} 已忽略。")`,**不计数**;
   非负 → 原值直传(旧版滑杆 0..120,下游 0..255,由 Normalizer 夹取),计数 +1。
3. 2 个 bool 键:缺失 → 跳过;有值 → 计数 +1。
4. 最后 `MigrationSource = migratedFields > 0 ? "qsettings-1.6.x" : null`。
5. 调用 `SettingsNormalizer.Normalize(...)`,把迁移 issues 与归一化 issues **按此顺序拼接**。
6. 返回 `MigrationResult(Settings, Issues, MigratedFields)`;`MigratedAnything => MigratedFields > 0`。

测试锁定:全 7 键 → `MigratedFields=7`、无 issue、MigrationSource `"qsettings-1.6.x"`、值原样;
空 reader → 0、默认 Balanced、MigrationSource null;`Turbo` → Balanced + issue;
旧版 speed 120 保留;负 speed 忽略且用默认 60。

### 5.5 旧版注册表读取器 `LegacyQSettingsReader`

候选路径(按顺序探测,只读):

```
Software\github.com\AlexIII\tcc-g15\AWCC     // Qt 把 "/" 当层级分隔符(最可能)
Software\github.com/AlexIII/tcc-g15\AWCC     // "/" 原样
Software\AWCC\AWCC                            // 兜底
```

- `ResolvePath()`:`Registry.CurrentUser.OpenSubKey(candidate)` 非 null 且 `ValueCount > 0` 才采用;
  `UnauthorizedAccessException`/`SecurityException` → 继续下一个候选;都失败 → null。
- `HasLegacyData => ResolvedPath != null`;`ResolvedPath` 可为 null。
- `GetString(key)` = `ReadRaw(key)`:
  - `Registry.GetValue(@"HKEY_CURRENT_USER\" + path, key, null)`;
  - null → null;string → 原样;其他类型 → `Convert.ToString(value, InvariantCulture)`;
  - `Unwrap`:若以 `@Variant(` 开头且以 `)` 结尾 → 去掉首 9 字符和末尾 `)`;再去掉首尾成对的 `"`。
- `GetInt(key)`:`int.TryParse` 成功返回值,否则 null。
- `GetBool(key)`:`Trim().ToLowerInvariant()`;`"true"/"1"/"yes"/"on"` → true;
  `"false"/"0"/"no"/"off"` → false;其他 → null。
- 读注册表时捕获 `UnauthorizedAccessException`/`SecurityException` → null。

### 5.6 设置问题模型

```csharp
readonly record struct SettingsIssue(string Field, string Message);
sealed record SettingsNormalizationResult(AppSettings Settings, IReadOnlyList<SettingsIssue> Issues);
sealed record MigrationResult(AppSettings Settings, IReadOnlyList<SettingsIssue> Issues, int MigratedFields)
{ bool MigratedAnything => MigratedFields > 0; }
```

- `JsonSettingsStore.LastLoadIssues` 保存最近一次 `Load` 的 issue 列表(文件级 + 归一化级)。
- 迁移 issue 的 `Field` 是 QSettings key(而非属性名)。

---

## 6. JSON 持久化

### 6.1 位置解析

1. `JsonSettingsStore.DefaultPath` =
   `Path.Combine(Environment.GetFolderPath(ApplicationData), "TccG15Modern", "settings.json")`
   → `%APPDATA%\TccG15Modern\settings.json`。
2. 宿主(`AppPaths`)实际使用:
   - 数据目录候选顺序:`TCCG15_DATA_DIR`(环境变量,存在且非空白时 `GetFullPath`)→
     `%APPDATA%\TccG15Modern` → `%LOCALAPPDATA%\TccG15Modern` → `%TEMP%\TccG15Modern`;
   - 第一个「可写」候选胜出:可写判定 = `CreateDirectory` + 写 `.write-probe`(UTF-8 无 BOM)+ 删除;
     捕获 `IOException`/`UnauthorizedAccessException`/`NotSupportedException`;
   - `UsedFallback = 选中索引 > 0`;全都不可写时返回首选路径(让上层 catch 兜底);
   - `SettingsPath = DataDirectory/settings.json`;日志目录 `DataDirectory/logs`。
3. 显式构造 `new JsonSettingsStore(path)` 时完全以该 path 为准(测试/导入用)。

### 6.2 序列化选项

```csharp
new JsonSerializerOptions {
    WriteIndented = true,
    PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    DefaultIgnoreCondition = JsonIgnoreCondition.Never,   // null 也写
    Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping, // 中文原样,不转 \uXXXX
    Converters = { new ThemePreferenceConverter(), new ThermalModeJsonConverter(),
                   new JsonStringEnumConverter() },
}
```

- 字段名全部 camelCase:首字母小写,其余原样(如 `HotKeyVk`→`hotKeyVk`、`CpuC`→`cpuC`)。
- `MinimizeOnClose`/`WindowX` 等 null 值会输出 `null`;空曲线输出 `[]`。
- 中文(预设名 `"均衡"` 等)按 UTF-8 原样写出。

### 6.3 原子写 `Save(AppSettings)`(无 try/catch,异常向上抛)

```
directory = Path.GetDirectoryName(_path) ?? "."
Directory.CreateDirectory(directory)
temp = _path + ".tmp"
json = JsonSerializer.Serialize(settings, JsonOptions)
using FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None)
  using StreamWriter(stream): writer.Write(json); writer.Flush(); stream.Flush(flushToDisk: true)
File.Move(temp, _path, overwrite: true)
```

- 断电/崩溃不会留下半截 JSON;成功保存后 `.tmp` 必须不存在(测试断言)。
- `Save` 失败不会自动 fallback,由宿主捕获并记录。

`SaveTo(string path, AppSettings settings)`(导出):

- `settings null` → `ArgumentNullException`;`path` null/空白 → `ArgumentException`。
- 取 `Path.GetFullPath(path)` 的目录,非空则 `CreateDirectory`;其余原子写步骤与 `Save` 相同(`temp = path + ".tmp"`)。

### 6.4 读取 `Load()`

```
issues = []
raw = null
try:
    if File.Exists(_path):
        raw = Deserialize<AppSettings>(File.ReadAllText(_path), JsonOptions)
    else:
        issues.Add(("file", $"配置文件不存在,使用默认值:{_path}"))
catch (IOException | UnauthorizedAccessException | JsonException ex):
    issues.Add(("file", $"读取配置失败,使用默认值:{ex.Message}"))

result = SettingsNormalizer.Normalize(raw)
issues.AddRange(result.Issues)
LastLoadIssues = issues
return result.Settings
```

- 文件缺失/坏 JSON 时 `raw` 为 null → 归一化再追加 `配置为空,已使用默认值。` → 至少 2 条 issue。
- 合法文件但字段值越界 → 文件级 0 条(不触发),归一化 issue 若干。
- 有效且全部合法 → `LastLoadIssues.Count == 0`(测试断言)。
- 只捕获这三类异常;其他异常向上抛。

### 6.5 枚举宽容解析(两个自定义转换器)

`ThemePreferenceConverter`(`internal`):

- `String` → `Enum.TryParse(ignoreCase:true)` 且 `Enum.IsDefined` → 值;否则 `System`。
- `Number` 且 `TryGetInt32` 且 `Enum.IsDefined` → `(ThemePreference)value`;否则落到下一行。
- 其他 token(`Skip()` 后)→ `System`。
- `Write` → `writer.WriteStringValue(value.ToString())`,即 `"System"`/`"Light"`/`"Dark"`。

`ThermalModeJsonConverter`(`internal`):完全同构,兜底 `Balanced`;`Write` 写枚举名
(`"Custom"`、`"Balanced"`、`"GMode"`、`"UsttCool"` …)。

- 数字形式同样接受(只要是已定义值)。
- 未知字符串/未来枚举值**不会**导致整份配置失败。
- 旧版字符串 `G_Mode`/`G Mode` **只**用于 QSettings 迁移;JSON 里按枚举名解析,
  写出来的是 `"GMode"`(不是 `"G_Mode"`)。
- 注册的 `JsonStringEnumConverter` 是被自定义转换器兜底的通用项(AppSettings 目前没有其他枚举字段)。

### 6.6 导入 `TryLoadFrom(string path, out string? error)`

```
if !File.Exists(path): error = "文件不存在:" + path; return null
json = ReadAllText(path)
raw = Deserialize<AppSettings>(json, JsonOptions)
if raw == null: error = "文件内容为空或不是合法配置。"; return null
error = null; return Normalize(raw).Settings
catch (IOException | UnauthorizedAccessException | JsonException ex):
    error = "读取配置失败:" + ex.Message; return null
```

- 与 `Load` 一样只捕获三类异常,绝不把界面带崩。
- 导入**只返回归一化后的设置**,不向调用方暴露 issue(宿主自行记录)。
- 没有 schema 版本拒绝逻辑:任何能反序列化的文件都会经归一化后接受。
- 导出/导入字段与 `SaveTo` 共用同一套 `JsonOptions`,可往返。

### 6.7 损坏处理策略

| 场景 | 行为 |
|---|---|
| 文件不存在 | 默认值 + file issue + 归一化 issue |
| 坏 JSON / 空文件 / 权限错误 | 默认值 + file issue + 归一化 issue |
| JSON 顶层 `null` | 默认值 + 归一化 issue(Load);导入返回错误 |
| 未知枚举字符串/数字 | 单字段回退(System/Balanced),无 issue,整份配置保留 |
| 越界数字/未知预设/坏曲线 | 归一化夹取/回退 + issue,其余字段保留 |
| 缺字段 | 保留属性默认值 |

---

## 7. 测试清单(132 个 `[Fact]`,逐条断言)

> 测试框架为自研极简 `[Fact]` + `Assert`(`Program.Main` 反射发现,按类型名排序、方法反射序执行,
> 可用命令行子串过滤);以下断言按源码逐字整理。

### 7.1 `ProtocolTests`(10)

| 测试 | 断言/不变量 |
|---|---|
| `SensorTemperatureEncodesIdAndSelector` | `SensorTemperature(1)=0x0104`,`(48)=0x3004` |
| `FanReadsUseSelectors5And6` | `FanRpm(49)=0x3105`,`FanRpmPercent(50)=0x3206`,`FanRpm(99)=0x6305` |
| `FanSensorCountAndAtIndex` | `FanSensorCount(51)=0x3301`;`FanSensorAt(50,0)=0x00003202`;index1 = +0x10000;index2=`0x023202` |
| `ThermalModeArgUsesSelector1` | `Custom=0x0001`,`Balanced=0x9701`,`UsttBalanced=0xA001`,`GMode=0xAB01` |
| `FanSpeedClampsTo8Bits` | `(51,0)=0x003302`,`(51,100)=0x643302`,`(51,200)=0xC83302`,`(51,999)=0xFF3302`,`(51,-5)=0x003302` |
| `IdsOutsideProtocolRangeAreRejected` | `SensorTemperature(0)/(49)`、`FanRpm(48)/(100)`、`FanSensorAt(50,256)` 均抛 `ArgumentOutOfRangeException` |
| `TryVariantsReportRangeWithoutThrowing` | `TrySensorTemperature(1)` true 且 0x0104,`(0)` false;`TryFanSpeed(51,300)` true 且 0xFF3302,`(1,100)` false |
| `ResultInterpretsInvalidAndSuccess` | `TryGetValue(Invalid)` false;`64→64`;`IsSuccess(0)` true、`(1)` false |
| `ResultNormalizesComVariants` | `55→55`;`-1→Invalid` 且不可读;`"2180"→2180`;`null`、`2^32`、`3.14` 均 false |
| `LegacyModeNamesRoundTrip` | `"G_Mode"→GMode` 且 `ToLegacyName→"G_Mode"`;`"Balanced"→Balanced`;`"nonsense"` false;`IsUserSelectable(UsttCool)` false |

### 7.2 `DeviceTests`(12)

| 测试 | 断言/不变量 |
|---|---|
| `ReadsTemperatureForKnownSensor` | `ReadTemperature(1)=55`,`(6)=48` |
| `InvalidIdsAreRejectedWithoutTouchingHardware` | 温度(0)/RPM(10) 为 null,`SetFanSpeed(10,100)` false,`channel.Invocations=0` |
| `SensorFailureReturnsNullNotZero` | `TemperatureInvalid` 时 `ReadTemperature(1)` 为 null |
| `SetModeWritesRequiredArg` | `SetMode(GMode)` true 且通道 `CurrentMode=GMode` |
| `BalancedProbesUsttOnceAndDoesNotDoubleWrite` | 首次 Balanced 只写 1 次 `0xA001`,通道模式 `UsttBalanced`,`UsttBalancedWorks=true`;第二次仍写 `0xA001`(累计 2 次) |
| `BalancedFallsBackTo151WhenUsttRejected` | USTT 被拒 → `UsttBalancedWorks=false`,通道模式 `Balanced`,拦截 1 次、落到设备 1 次 |
| `DegradesAfterFailuresAndStopsCalling` | 1 次失败 `Unknown`;2 次 `Degraded`;累计 10 次 `Unavailable`;之后读写都不再调用通道;+31 s 允许一次只读探测 |
| `RecoversAfterTransportHeals` | 10 次成功 `Ok`;10 次失败 `Unavailable`;恢复 +31 s `TryRecover()` true → `Ok`,随后读非 null |
| `FanSpeedWriteIsClampedAndTracked` | `SetFanSpeed(51,999)`→255;`(51,-3)`→0 |
| `ImplausibleTemperatureBecomesNullButZeroStaysValid` | 传感器 6 返回 `0xFFFFFFFE` → null;传感器 1 返回 0 ℃ 仍为 0(合法) |
| `NegativeFanPercentIsNull` | selector 6 返回 `0xFFFFFFFE` → `ReadFanRpmPercent(50)` null |
| `StatsAreCounted` | 1 次读 + 1 次模式写 → `Reads=1`,`Writes=1`,`Failures=0` |

### 7.3 `DiscoveryTests`(9)

| 测试 | 断言/不变量 |
|---|---|
| `StandardTopologyMapsFansToRoles` | 2 风扇;fan50 = Cpu/Sensor,fan51 = Gpu |
| `SensorEvidenceDecidesRoleWhenNoHintExists` | fan70(sensor1)/fan80(sensor6) → Cpu/Sensor、Gpu/Sensor |
| `HintTableIsUsedWhenSensorsSayNothing` | fan50 无传感器 → Cpu/Hint |
| `ConflictBetweenSensorAndHintBecomesUnknown` | fan51 关联 sensor1 → Unknown/Conflict,`DisplayName` 含 `Fan 1` |
| `TopologyCacheRestoresRolesAndValidates` | `Capture` 后 `Matches` true;`Restore` 得 Cpu/Gpu;对调传感器的 stale 条目 `Matches` false |
| `UnknownFanIdUsesSensorOnly` | fan70(sensor6) → Gpu/Sensor |
| `NoSensorsAndNoHintMeansUnknownRole` | fan70 无传感器 → Unknown,`PrimarySensorId=null`,名称含 `Fan 1` |
| `SensorCountIsCappedToDefendAgainstGarbage` | 驱动报 40 个传感器 → 只保留 `FanDiscovery.MaxSensorsPerFan = 16` |
| `EmptySystemYieldsNoFans` | 无风扇 → 空列表 |

### 7.4 `ComChannelTests`(6)

| 测试 | 断言/不变量 |
|---|---|
| `MethodNamesMatchUpstreamWmiDocument` | `ThermalInformation→"Thermal_Information"`,`FanSensors→"GetFanSensors"`,`ThermalControl→"Thermal_Control"` |
| `PassesEncodedArgToSession` | 传感器 6 编码 `0x0604`,返回 50,调用记录方法名正确、仅 1 次 |
| `TransportFailureIsReportedNotThrown` | 会话关闭 → `TryInvoke` false,raw=0,错误含 `closed` |
| `InParameterNameIsExposedForDiagnostics` | 入参名 `"arg"` 可读出 |
| `DisposeClosesUnderlyingSession` | Dispose 后会话 `IsOpen=false`,再调用 false |
| `DeviceLayerWorksOverComSessionAbstraction` | 温度(1)=61、RPM(51)=1800、发现 2 风扇且角色 Cpu/Gpu |

### 7.5 `ProbeTests`(6)

| 测试 | 断言/不变量 |
|---|---|
| `ProbeReportsFansAndSensors` | `ChannelOpened` true,`HasFans` true,2 风扇,扫描 48 个传感器,2 个有温度,2 条延迟记录,`Error=null` |
| `ProbeIsReadOnly` | 探测后 `CurrentMode=null`、无风扇写、`ThermalControl` 调用 0 次 |
| `ProbeRendersMarkdown` | 报告含 `"TCC-G15 硬件自检报告"`、`"方法入参名"`、`` `arg2` ``、`"风扇(2 个)"`、`"传感器扫描"`、`"未探测(只读模式不会写)"` |
| `ProbeHandlesEmptySystem` | `HasFans` false;Markdown 含 `"没有发现任何风扇"` |
| `ProbeHandlesTransportFailureWithoutThrowing` | `ChannelOpened` true、`HasFans` false、0 个有效温度;Markdown 含 `"失败"` |
| `ProbeSkipsSensorScanWhenDisabled` | `ScanSensors=false` → `SensorScan` 为空,`HasFans` 仍 true |

### 7.6 `FailSafeTests`(13)

| 测试 | 断言/不变量 |
|---|---|
| `TripsOnlyAfterTriggerDelay` | 首次 60/90 不触发;正好 +8.000 s 不触发(严格 >);+8.150 s 触发,State=Tripped,Reason=Temperature,ModeToRestore=Balanced |
| `DroppingBelowThresholdResetsTimer` | 高温 6 s → 正常读数 → 再 6 s 高温不触发(计时重启) |
| `CpuThresholdAlsoTrips` | CPU 96 持续 9 s 触发,ModeToRestore=Custom |
| `WarningStateNearThreshold` | GPU 82(阈值 85−3)→ State=Warning,不触发 |
| `RestoresPreviousModeAfterResetDelay` | 从 Custom 触发;恢复 30 s 不复位;第 61 s 复位,ShouldRestore=true,ModeToRestore=Custom,State=Idle |
| `TripWhileAlreadyInGModeHasNothingToRestore` | 触发时当前已是 GMode → ModeToRestore=null;复位 ShouldRestore=true,ModeToRestore=null |
| `SensorFailureNeedsConsecutiveFailures` | 连续 2 次全 null 不触发;第 3 次只开始计时;+9 s 触发,Reason=SensorFailure |
| `SingleMissingReadingDoesNotTrip` | 每 3 拍缺一次 CPU,持续 20 s + 正常读数 → 不触发 |
| `ConcurrentConfigureAndTickDoesNotThrow` | 配置线程反复 Configure/SetEnabled/Notify 与 3000 次 Tick 并发:不抛异常,State 是已定义枚举 |
| `DisabledMachineNeverTrips` | Enabled=false,100/95 持续 30 s → 不触发,State=Warning |
| `ManualModeChangeCancelsRestoreTarget` | 触发后 NotifyUserModeChanged → 复位时 ShouldRestore=true 但 ModeToRestore=null |
| `SetEnabledFalseClearsTripState` | 触发后 SetEnabled(false) → State=Idle,ModeWhenTripped=null |
| `TimeUntilTripIsReportedForUi` | 高温 3 s 后剩余 ≈5 s(四舍五入整数断言 5) |

### 7.7 `CurveTests`(9)

| 测试 | 断言/不变量 |
|---|---|
| `InterpolatesBetweenNodes` | 3 点 (40,0)(60,100)(80,200):`Interpolate(50)=50`,`(70)=150` |
| `ClampsAtBothEnds` | `(20)=0`,`(100)=200` |
| `RisingSpeedIsImmediate` | `Evaluate(50)=50`,`Evaluate(70)=150` |
| `FallingSpeedHoldsInsideHysteresisBand` | 70 ℃→150 后:69→150,68→150,66→130(带内保持,出带下降) |
| `CurveKeepsFallingAsTemperatureDrops` | 70→150,66→130,60→100,45→25 |
| `SpeedIsClampedToConfiguredLimits` | min=60/max=200 时 `Interpolate(40)=60`,`(95)=200` |
| `ValidationRejectsBadCurves` | 空/单点/温度倒序/温度重复/温度 10 均返回非 null;合法双点返回 null |
| `NormalizeSortsAndDeduplicates` | `[(70,120),(40,10),(70,130)]` → 2 点,温度 40、70,后者速度 130 |
| `PresetsAreMonotonic` | 三预设均 `Validate` 通过;30..99 ℃ 逐度 `Interpolate(temp+1) >= Interpolate(temp)` |

### 7.8 `HistoryTests`(9)

| 测试 | 断言/不变量 |
|---|---|
| `AddsAndReportsLatest` | 2 条后 Count=2,`TryGetLatest` true,最新 CpuC=60 |
| `OverflowKeepsNewestInOrder` | 容量 3 写 5 条 → Count=3,枚举为 2,3,4(最旧→最新) |
| `ClearResetsBuffer` | Clear 后 Count=0,`TryGetLatest` false |
| `DownsampleAggregatesPerBucket` | 1 min 桶,0/10/59/70/75 s → 2 桶;桶0 CpuC=50,桶1 CpuC=85 |
| `MissingValuesAreNotCountedAsZero` | CPU 全 null → 1 桶,CpuC=null,GpuC=45 |
| `InvalidCapacityIsRejected` | `new HistoryBuffer(0)` 抛 `ArgumentOutOfRangeException` |
| `FullBufferAllocatesNothingPerAdd` | 满容量后再 10000 次 Add 分配 0 字节 |
| `RecentReturnsLastSamplesInOrderAfterWrap` | 容量 5 写 8 条,`Recent(3)` = 5,6,7 |
| `RecentToleratesSmallBuffer` | `Recent(50)` 得 2 条且末条为 2;`Recent(0)` 空;空缓冲 `Recent(10)` 空 |

### 7.9 `SettingsTests`(15)

| 测试 | 断言/不变量 |
|---|---|
| `NormalizerClampsOutOfRangeValues` | 999→255、−5→0、10→500、200→100、10→50;issues≥4 |
| `GlassDefaultsOffAndRoundTrips` | 默认 Glass=false、Motion=true;显式 true/false 经归一化保留 |
| `NormalizerRejectsNonSelectableMode` | `UsttCool` → Balanced,issues>0 |
| `NormalizerAcceptsNullAsDefaults` | null → SamplePeriod=1000、CpuThreshold=95、issues 恰为 1 |
| `MigratesLegacyRegistryValues` | MigratedFields=7;GMode;90/75;92/80;FailSafeEnabled=false;MinimizeOnClose=true;MigrationSource=`"qsettings-1.6.x"`;无 issue |
| `MigrationKeepsDefaultsForMissingKeys` | 0 字段、`MigratedAnything` false、Balanced、MigrationSource=null |
| `UnknownLegacyModeFallsBackWithIssue` | `"Turbo"` → Balanced,issues>0 |
| `LegacySpeedValuesArePreservedThenNormalized` | 旧值 120 原样保留 |
| `NegativeLegacySpeedIsIgnored` | −10 被忽略,CpuFanSpeed=默认 60,issues>0 |
| `NormalizerClampsFailSafeTimings` | Trigger 1→3、Reset 9999→300,issues≥2 |
| `NormalizerSortsAndClampsCurvePoints` | (95,400)(30,−3)(60,150)(60,160) → 3 点:(30,0),(60,160),(95,255) |
| `NormalizerDropsSinglePointCurveAndUnknownPreset` | 预设 `"涡轮"`→`"均衡"`;单点 GpuCurve→空;issues≥2 |
| `CurveConversionRoundTripsThroughSettings` | CPU 曲线逐点往返一致;GPU 未配置 → 回退预设(点数=均衡预设点数) |
| `FailSafeOptionsComeFromSettings` | Enabled=false、88/70、15 s、120 s、TripOnSensorFailure=false 全部正确映射 |
| `NormalizerResetsInsaneWindowGeometry` | X/Y/W/H 全部 null,issues≥4 |

### 7.10 `SettingsToleranceTests`(1)

| 测试 | 断言/不变量 |
|---|---|
| `UnknownEnumValuesFallBackToDefaults` | `{"mode":"FutureMode","theme":"FutureTheme"}` 导入:error=null、Mode=Balanced、Theme=System |

### 7.11 `AppStorageTests`(13)

| 测试 | 断言/不变量 |
|---|---|
| `JsonStoreRoundTripsSettings` | GMode/90/Dark 往返一致;`LastLoadIssues` 0;`.tmp` 不存在 |
| `JsonStoreFallsBackToDefaultsWhenMissing` | 默认 SamplePeriod=1000,issues≥1 |
| `JsonStoreSurvivesCorruptFile` | 坏 JSON → Mode=Balanced,issues>0 |
| `JsonStoreNormalizesOutOfRangeValues` | `cpuThresholdC=300`→100、`samplePeriodMs=5`→500,issues≥2 |
| `LegacyReaderReportsNoDataWhenAbsent` | 无旧数据:helper 返回 0,GetString/GetBool/GetInt 均 null |
| `RollingLogWritesAndRotates` | 日志存在,含 `[INFO]` 与 `line 199` |
| `RollingLogRotatesWhenExceedingLimit` | 超出上限后存在 `app.1.log` |
| `RollingLogRespectsMinimumLevel` | Warn 级别下不含 `debug-line`,含 `warn-line` |
| `SingleInstanceRejectsSecondOwner` | 第一个非 null、第二个 null、Dispose 后第三个非 null |
| `AutostartXmlContainsEscapedPathAndArguments` | 含 `TCC-G15-Modern`、`HighestAvailable`、`--minimized`、转义后的 exe 路径,不含占位注释 |
| `AutostartRejectsNonExePath` | `...\python.exe\script.py` 抛 `ArgumentException` |
| `FanTopologyStoreRoundTrips` | 2 条;fan50→sensor1,fan51→sensor6 |
| `AutostartWritesUtf16XmlToTemp` | 文件存在,BOM = FF FE |

### 7.12 `SessionTests`(18)

| 测试 | 断言/不变量 |
|---|---|
| `GpuTemperaturePrefersDriverSource` | 驱动源 52 → GpuC=52,CpuC=55(AWCC 的 48 被忽略) |
| `GpuTemperatureFallsBackToAwccWhenNoDriverSource` | 无驱动源 → GpuC=48 |
| `GpuDriverGlitchBridgesWithLastValueAndRejectsZeroFallback` | 50 → 两次 null 仍 50 → 第三次回退 AWCC 传感器 6=0 → GpuC=null |
| `ConcurrentCurveUpdatesDoNotBreakSampling` | 曲线并发替换下跑 1500 tick:ConsecutiveErrors=0,Sequence≥1500 |
| `FailSafeWriteFailureDoesNotStayTripped` | 写模式失败:最新状态≠Tripped,Applied>0,Latest.Mode=Balanced |
| `TickPublishesTemperatureAndRpm` | 55/48,RPM 非 null,Mode=Balanced,Health=Ok,CpuFan/GpuFan 角色正确 |
| `TickPublishesFanRpmPercent` | Custom 120/90:第 2 tick 快照百分比 120/90,通道 fan50=120(先读后写) |
| `TickAddsHistorySample` | 2 tick → History.Count=2 |
| `FailSafeTripsIntoGModeThroughController` | 92 ℃:t0 不触发、+9 s 触发;快照 Mode=GMode、控制器=GMode、State=Tripped、Applied=1 |
| `FailSafeRestoresPreviousMode` | 初始 Custom → 触发进 GMode → 降温 +61 s → 快照与控制器均回到 Custom |
| `CustomModeWritesFanSpeeds` | Custom 120/90 → 通道 fan50=120、fan51=90 |
| `NonCustomModeNeverWritesFans` | Balanced 下 SetCustomSpeeds(200,200) → 无任何风扇写 |
| `FanWritesAreThrottledAndCoalesced` | 首次 2 写;50 ms 同值不写;改 200 后 100 ms 处被限流;再等 200 ms → 新增 2 写且 fan50=200 |
| `CurveDrivesFanSpeedInCustomMode` | flat 60 曲线、70 ℃ → fan50=60 |
| `TransportFailureDoesNotThrowAndKeepsSnapshotConsistent` | 首拍温度 null;21 拍后 Health=Unavailable、IsDeviceUsable=false、ConsecutiveErrors=0 |
| `UnavailableChannelDoesNotTripFailSafe` | 25 拍传输失败:State=Idle、mode.Applied=0、Health=Unavailable |
| `MissingFansProduceNullRpmWithoutThrowing` | 无风扇:CpuFanSpeed=null、CpuRpm=null、ConsecutiveErrors=0 |
| `TickDoesNotAllocateAfterWarmup` | 预热后 1000 tick 分配 0 字节(1 Hz 路径零分配) |

### 7.13 `HostRuntimeTests`(11)

| 测试 | 断言/不变量 |
|---|---|
| `WatchdogDetectsStallAgainstManualClock` | 初始 stalled;Beat 后 false;+2 s(阈值 3 个周期)仍 false;+1.5 s true |
| `SamplingLoopTicksAndStopsCleanly` | 至少 3 tick;Stop 后 IsRunning=false,60 ms 内 tick 数不变,LastTickAt 有值 |
| `SamplingLoopSurvivesThrowingCallback` | 回调连抛 3 次仍 ≥6 tick,Errors≥3,onError≥3 |
| `SamplingLoopStartIsIdempotentAndStopWithoutStartIsSafe` | Stop 后 Start 抛 `InvalidOperationException`(单次使用) |
| `SessionMarkerDetectsDirtyExit` | 初始 false;Begin(GMode) 后 dirty=true 且 mode=GMode;Clear 后 false |
| `SessionMarkerTreatsGarbageAsDirtyWithSafeDefault` | 内容 `"not a marker"` → dirty=true 且回退 Balanced |
| `HotkeyServiceRegistersAndUnregisters` | 注册成功/error=null/IsRegistered/1 条 VK 0x80;二次注册幂等;Dispose 注销 1 次 |
| `HotkeyServiceCanReRegisterAfterUnregister` | 注销后可再注册,累计 2 次注册 |
| `HotkeyServiceSurfacesBackendError` | 后端拒绝 → false,error 含 `占用`,未注册 |
| `HotkeyServiceRejectsInvalidKey` | VK 0x00 → false,error 含 `非法`,0 次注册 |
| `HotkeyServicePassesModifiersThrough` | Control|Alt 原样透传,VK 0x70 |

---

## 8. 快速核对表(实现时逐项打勾)

- [ ] `Tick` 读顺序:CPU 温 → GPU 温 → CPU RPM → GPU RPM → CPU% → GPU% → 模式 → 健康判定。
- [ ] GPU:驱动源优先,连续 2 次 null 沿用旧值,第 3 次起回退 AWCC 且 `>0` 才有效。
- [ ] `Health Unknown/Unavailable` → 不触发保护、不累计传感器失败、只做恢复待写。
- [ ] 模式写入仅三处;写失败分别对应 5 s 退避 / CancelTrip / 忽略。
- [ ] Custom 才写风扇;曲线>固定值;Coalesced/Throttled 回报上次真实值;失败回报固定值。
- [ ] 快照 13 个字段、序号只增成功 tick、异常返回旧 `Latest`。
- [ ] 失效保护:阈值 `>=`,延迟严格 `>`,复位从最后一次高温起算,Warning=阈值−3。
- [ ] 曲线:夹取、排序去重、严格递增校验、滞后(降速需 ≤ 上次温度−3)、AwayFromZero 舍入。
- [ ] 写入器:死区优先于限流,失败不记忆,`SkippedCount` 含两类跳过。
- [ ] 历史:7200 容量、环形下标、`Recent` 升序、按桶整数平均、缺失跳过。
- [ ] 设置:默认值表、归一化顺序与中文 issue 文案、上限 CPU 100/GPU 95。
- [ ] 迁移:7 个键、负数忽略、未知模式保留默认、`qsettings-1.6.x` 标记。
- [ ] JSON:camelCase、缩进、中文不转义、null 保留、`.tmp` + `File.Move` 原子写、宽容枚举。
- [ ] 132 个测试的断言全部可复现。
