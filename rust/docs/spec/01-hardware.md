# 01 — Hardware / Protocol / Device layer: exact behavioural specification

Extracted 1:1 from the C# implementation. This document contains **facts only** (types, numbers, ordering,
strings, error paths). No Rust design is proposed.

Provenance (all paths relative to repo root `tcc-g15-modern/`):

| Source file | Namespace | Role |
|---|---|---|
| `src/TccG15.Core/Protocol/AwccIds.cs` | `TccG15.Core.Protocol` | `AwccMethod` enum + id/selector constants |
| `src/TccG15.Core/Protocol/AwccArg.cs` | `TccG15.Core.Protocol` | arg encoder (bit layout) |
| `src/TccG15.Core/Protocol/AwccResult.cs` | `TccG15.Core.Protocol` | return-value interpretation / variant normalisation |
| `src/TccG15.Core/Protocol/ThermalMode.cs` | `TccG15.Core.Protocol` | mode enum + naming helpers |
| `src/TccG15.Core/Devices/IAwccChannel.cs` | `TccG15.Core.Devices` | transport abstraction + `ChannelHealth` |
| `src/TccG15.Core/Devices/AwccDevice.cs` | `TccG15.Core.Devices` | semantic layer, health state machine, stats |
| `src/TccG15.Core/Devices/FanDescriptor.cs` | `TccG15.Core.Devices` | `FanRole`, `FanRoleSource`, `FanDescriptor` |
| `src/TccG15.Core/Devices/FanDiscovery.cs` | `TccG15.Core.Devices` | fan scan 49..99 |
| `src/TccG15.Core/Devices/FanRoleResolver.cs` | `TccG15.Core.Devices` | role hints + resolution |
| `src/TccG15.Core/Devices/FanTopologyCache.cs` | `TccG15.Core.Devices` | capture/restore/match topology |
| `src/TccG15.Core/Devices/IGpuTemperatureSource.cs` | `TccG15.Core.Devices` | GPU temperature abstraction |
| `src/TccG15.Core/Time/IClock.cs` | `TccG15.Core.Time` | monotonic clock (consumed by `AwccDevice`) |
| `src/TccG15.Hardware/Wbem/IWbemSession.cs` | `TccG15.Hardware.Wbem` | COM session abstraction + `SimulatedWbemSession` |
| `src/TccG15.Hardware/Wbem/ComWbemSession.cs` | `TccG15.Hardware.Wbem` | real WMI COM session |
| `src/TccG15.Hardware/ComAwccChannel.cs` | `TccG15.Hardware` | `IAwccChannel` over `IWbemSession` |
| `src/TccG15.Hardware/SimulatedAwccChannel.cs` | `TccG15.Hardware` | scriptable fake channel |
| `src/TccG15.Hardware/UnavailableAwccChannel.cs` | `TccG15.Hardware` | always-failing placeholder |
| `src/TccG15.Hardware/Nvml/NvmlGpu.cs` | `TccG15.Hardware.Nvml` | NVML P/Invoke GPU temperature |
| `src/TccG15.Hardware/AdminCheck.cs` | `TccG15.Hardware` | `IsUserAnAdmin()` wrapper |
| `src/TccG15.Hardware/HardwareProbe.cs` | `TccG15.Hardware` | read-only self-test + markdown report |
| `src/TccG15.App/Devices/FanTopologyStore.cs` | `TccG15.App.Devices` | `fans.json` persistence |
| `src/TccG15.AppHost/DiagnosticsRunner.cs` | `TccG15.AppHost` | `--diagnostics` report wrapper |

Reference documents used for real-machine facts: `docs/06-WMI协议规格.md`, `docs/13-真机探测结果.md`
(Dell G15, BIOS 1.4x, 2026-12-08 / 2026-12-11, admin, `--diagnostics`).

Hardware layer is `[SupportedOSPlatform("windows")]`; `TccG15.Core` is platform-neutral (`net8.0`),
`TccG15.Hardware` targets `net8.0-windows`.

Layer split (must be preserved):

```
UI / Session / FailSafe
        │  (business semantics: ℃, RPM, mode)
        ▼
AwccDevice            ← arg encoding, return interpretation, health FSM, stats, locking
        │  IAwccChannel.TryInvoke(method, arg, out raw)
        ▼
ComAwccChannel  /  SimulatedAwccChannel  /  UnavailableAwccChannel
        │  IWbemSession.TryInvoke(methodName, arg, out raw)
        ▼
ComWbemSession (WbemScripting COM)          SimulatedWbemSession
        ▼
root\WMI : AWCCWmiMethodFunction
```

---

## 1. Public type inventory (exact signatures)

### 1.1 `TccG15.Core.Protocol`

```csharp
public enum AwccMethod : byte { ThermalInformation = 0, FanSensors = 1, ThermalControl = 2 }

public static class AwccIds
{
    public const int SensorFirst = 0x01;   // 1
    public const int SensorLast  = 0x30;   // 48
    public const int FanFirst    = 0x31;   // 49
    public const int FanLast     = 0x63;   // 99
    public const int KnownCpuSensor = 1;
    public const int KnownGpuSensor = 6;
    public static bool IsValidSensor(int sensorId);   // 1..48 inclusive
    public static bool IsValidFan(int fanId);         // 49..99 inclusive
}

public static class AwccArg
{
    public static uint SensorTemperature(int sensorId);                  // throws if sensor invalid
    public static uint FanRpm(int fanId);                                // throws if fan invalid
    public static uint FanRpmPercent(int fanId);                         // throws if fan invalid
    public static uint FanSensorCount(int fanId);                        // throws if fan invalid
    public static uint FanSensorAt(int fanId, int sensorIndex);          // throws on invalid fan or index
    public static uint ThermalModeArg(ThermalMode mode);                 // never throws
    public static uint FanSpeed(int fanId, int speed);                   // throws if fan invalid; speed clamped
    public static bool TrySensorTemperature(int sensorId, out uint arg); // false ⇒ arg = 0
    public static bool TryFanSpeed(int fanId, int speed, out uint arg);  // false ⇒ arg = 0
}

public static class AwccResult
{
    public const uint Invalid = 0xFFFFFFFFu;
    public const uint Unsupported = 0xFFFFFFFEu;
    public static bool IsInvalid(uint raw);                 // raw == 0xFFFFFFFF
    public static bool IsUnsupported(uint raw);             // raw == 0xFFFFFFFF || raw == 0xFFFFFFFE
    public static bool TryGetValue(uint raw, out int value); // false (value=0) iff raw == 0xFFFFFFFF
    public static bool IsSuccess(uint raw);                 // raw == 0  (writes)
    public static bool TryNormalize(object? variant, out uint raw);
}

public enum ThermalMode : byte
{ Custom=0, Quiet=150, Balanced=151, Performance=152, FullSpeed=153,
  UsttBalanced=160, UsttPerformance=161, UsttCool=162, UsttQuiet=163,
  UsttFullSpeed=164, UsttBatterySaver=165, GMode=171 }

public static class ThermalModes
{
    public static readonly ThermalMode[] UserSelectable; // [Custom, Balanced, GMode]
    public static bool TryParseLegacy(string? text, out ThermalMode mode);
    public static bool IsUserSelectable(ThermalMode mode);
    public static string ToDisplayName(ThermalMode mode);
    public static string ToLegacyName(ThermalMode mode);
}
```

### 1.2 `TccG15.Core.Devices`

```csharp
public enum ChannelHealth : int { Unknown = 0, Ok = 1, Degraded = 2, Unavailable = 3 }

public interface IAwccChannel : IDisposable
{
    bool TryInvoke(AwccMethod method, uint arg, out uint raw); // false = TRANSPORT failure (not "invalid value")
    bool IsOpen { get; }
}

public sealed class AwccDeviceOptions
{
    public int DegradeAfterFailures { get; init; } = 2;
    public int UnavailableAfterFailures { get; init; } = 10;
    public TimeSpan RecoveryProbeInterval { get; init; } = TimeSpan.FromSeconds(30);
}

public readonly record struct AwccDeviceStats(
    long Reads, long Writes, long Failures, ChannelHealth Health, bool? UsttBalancedWorks);

public sealed class AwccDevice
{
    public AwccDevice(IAwccChannel channel, IClock clock, AwccDeviceOptions? options = null); // throws ArgumentNullException
    public ChannelHealth Health { get; }
    public string? LastError { get; }
    public bool? UsttBalancedWorks { get; }
    public AwccDeviceStats SnapshotStats();
    public int? ReadTemperature(int sensorId);
    public int? ReadFanRpm(int fanId);
    public int? ReadFanRpmPercent(int fanId);
    public int? ReadFanSensorCount(int fanId);
    public int? ReadFanSensorAt(int fanId, int sensorIndex);
    public bool SetMode(ThermalMode mode);
    public bool SetFanSpeed(int fanId, int speed);
    public bool TryRecover();
    public void Dispose();               // ⇒ _channel.Dispose()
}

public enum FanRole : int { Unknown = 0, Cpu = 1, Gpu = 2 }
public enum FanRoleSource : int { None = 0, Sensor = 1, Hint = 2, Conflict = 3 }

public sealed record FanDescriptor(
    int Index, int FanId, IReadOnlyList<int> SensorIds, FanRole Role, FanRoleSource RoleSource)
{
    public string DisplayName { get; }        // "CPU" | "GPU" | $"Fan {Index + 1}"
    public int? PrimarySensorId { get; }      // SensorIds.Count > 0 ? SensorIds[0] : null
}

public sealed class FanRoleHints
{
    public static readonly FanRoleHints Default; // { 0x32 -> Cpu, 0x33 -> Gpu }
    public static readonly FanRoleHints Empty;
    public FanRoleHints(IReadOnlyDictionary<int, FanRole> byFanId); // defensive copy
    public bool TryGet(int fanId, out FanRole role);
}

public static class FanDiscovery
{
    public const int MaxSensorsPerFan = 16;
    public static IReadOnlyList<FanDescriptor> Discover(AwccDevice device, FanRoleHints? hints = null);
}

public static class FanRoleResolver
{
    public static IReadOnlyList<FanDescriptor> Resolve(IReadOnlyList<FanDescriptor> fans, FanRoleHints? hints = null);
    public static FanRole RoleFromSensors(IReadOnlyList<int> sensorIds);
}

public sealed record FanTopologyEntry(int FanId, IReadOnlyList<int> SensorIds);

public static class FanTopologyCache
{
    public static IReadOnlyList<FanTopologyEntry> Capture(IReadOnlyList<FanDescriptor> fans);
    public static IReadOnlyList<FanDescriptor> Restore(IReadOnlyList<FanTopologyEntry> entries, FanRoleHints? hints = null);
    public static bool Matches(AwccDevice device, IReadOnlyList<FanTopologyEntry> entries);
}

public interface IGpuTemperatureSource
{
    string? Name { get; }        // NVML device name; null when unavailable
    int? ReadTemperature();      // ℃, null on any failure — never throws
}
```

`IClock` (`TccG15.Core.Time`) — the only time source `AwccDevice` may use:

```csharp
public interface IClock { TimeSpan Now { get; } }           // monotonic
public sealed class StopwatchClock : IClock                 // Stopwatch.StartNew().Elapsed
public sealed class ManualClock : IClock                    // settable, Advance(delta), AdvanceSeconds(double)
```

### 1.3 `TccG15.Hardware.Wbem`

```csharp
public interface IWbemSession : IDisposable
{
    bool IsOpen { get; }
    string? LastError { get; }                              // null after a successful invoke
    string? GetInParameterName(string methodName);          // diagnostic, null when unknown
    bool TryInvoke(string methodName, uint arg, out uint raw);
}

public sealed class ComWbemSession : IWbemSession
{
    public const string WmiClassName = "AWCCWmiMethodFunction";
    public const string Namespace = @"root\WMI";
    public static ComWbemSession? TryOpen(out string? error); // null + error on any failure
}

public sealed class SimulatedWbemSession : IWbemSession
{
    public bool IsOpen { get; set; } = true;
    public string? LastError { get; set; }
    public Dictionary<string, string?> InParameterNames { get; }   // all 3 methods -> "arg"
    public List<(string Method, uint Arg)> Calls { get; }
    public void Handle(string methodName, Func<uint, (bool Ok, uint Raw)> handler);
}
```

### 1.4 `TccG15.Hardware` (Windows)

```csharp
public sealed class ComAwccChannel : IAwccChannel
{
    public const string MethodThermalInformation = "Thermal_Information";
    public const string MethodFanSensors        = "GetFanSensors";
    public const string MethodThermalControl     = "Thermal_Control";
    internal ComAwccChannel(IWbemSession session);
    public bool IsOpen { get; }                       // ⇒ session.IsOpen
    public string? LastError { get; }                 // ⇒ session.LastError (NOT on IAwccChannel)
    public static ComAwccChannel? TryOpen(out string? error);
    public static ComAwccChannel FromSession(IWbemSession session);
    public static string GetMethodName(AwccMethod method);               // throws on unknown
    public bool TryInvoke(AwccMethod method, uint arg, out uint raw);
    public string? GetInParameterNameForDiagnostics(string methodName);
    public void Dispose();
}

public sealed class SimulatedChannelOptions
{
    public bool StandardTwoFans { get; init; } = true;
    public bool TemperatureInvalid { get; init; }
    public bool TransportFailure { get; init; }
    public Func<int, int>? TemperatureFromSpeed { get; init; }   // ⚠ result is discarded (see §8)
    public bool RecordCalls { get; init; } = true;
}

public sealed class SimulatedAwccChannel : IAwccChannel
{
    public SimulatedAwccChannel(SimulatedChannelOptions? options = null);
    public SimulatedChannelOptions Options { get; }
    public Func<int, int?> TemperatureProvider { get; set; }
    public Func<int, int, int> RpmProvider { get; set; }         // default (_, speed) => 1000 + speed*40
    public int Invocations { get; }
    public IReadOnlyList<(AwccMethod Method, uint Arg)> Calls { get; }
    public bool IsOpen { get; }                                  // always true
    public ThermalMode? CurrentMode { get; }
    public IReadOnlyDictionary<int, int> FanSpeedPercent { get; }
    public void SetFan(int fanId, params int[] sensorIds);
    public void ClearFans();
    public bool TryInvoke(AwccMethod method, uint arg, out uint raw);
}

public sealed class UnavailableAwccChannel : IAwccChannel
{
    public UnavailableAwccChannel(string? reason = null);  // default "AWCC WMI 通道不可用"
    public string Reason { get; }
    public bool IsOpen { get; }        // false
    public string? LastError { get; }  // ⇒ Reason
    public bool TryInvoke(...);        // raw = 0xFFFFFFFF, returns false
}

public static class AdminCheck
{
    public static bool IsAdministrator();   // shell32!IsUserAnAdmin(), false on DllNotFound/EntryPointNotFound
}

public sealed class NvmlGpu : IGpuTemperatureSource, IDisposable
{
    public string? Name { get; }
    public static NvmlGpu? TryOpen(out string? error);
    public int? ReadTemperature();
    public void Dispose();
}

public readonly record struct SensorReading(int SensorId, int? TempC);

public sealed class ProbeOptions
{
    public bool ScanSensors { get; init; } = true;
    public bool IsAdministrator { get; init; }
    public IReadOnlyDictionary<string, string?>? InParameterNames { get; init; }
}

public sealed record ProbeReport(
    bool IsAdministrator, bool ChannelOpened, string? Error,
    IReadOnlyList<FanDescriptor> Fans, IReadOnlyList<SensorReading> SensorScan,
    IReadOnlyDictionary<string, string?> InParameterNames,
    IReadOnlyDictionary<string, double> LatencyMs,
    AwccDeviceStats DeviceStats, DateTimeOffset At)
{
    public bool HasFans { get; }        // Fans.Count > 0
    public string ToMarkdown();
}

public static class HardwareProbe
{
    public static ProbeReport Run(IAwccChannel channel, ProbeOptions? options = null); // throws if channel null
}
```

### 1.5 `TccG15.App.Devices`

```csharp
public static class FanTopologyStore
{
    public static IReadOnlyList<FanTopologyEntry>? TryLoad(string path);            // null on any failure
    public static void Save(string path, IReadOnlyList<FanTopologyEntry> entries);   // silent on IO failure
}
```

---

## 2. Protocol: arg encoding (bit-exact)

All three WMI methods take exactly **one** `uint32` argument. Layout (same for all):

```
 31        24 23        16 15         8 7          0
 +-----------+-----------+-----------+-----------+
 |   arg2    |   arg1    |    id     |  selector |
 +-----------+-----------+-----------+-----------+
```

Helpers: `Select(id, selector) = ((id & 0xFF) << 8) | selector`. Every payload is masked with `& 0xFF`.

| Action | Core method | Encoded arg | Notes |
|---|---|---|---|
| Read sensor temperature | `AwccArg.SensorTemperature(s)` | `((s & 0xFF) << 8) \| 0x04` | throws `ArgumentOutOfRangeException` if `s ∉ 1..48` |
| Read fan RPM | `AwccArg.FanRpm(f)` | `((f & 0xFF) << 8) \| 0x05` | throws if `f ∉ 49..99` |
| Read fan RPM % | `AwccArg.FanRpmPercent(f)` | `((f & 0xFF) << 8) \| 0x06` | throws if `f ∉ 49..99` |
| Read fan sensor count | `AwccArg.FanSensorCount(f)` | `((f & 0xFF) << 8) \| 0x01` | throws if `f ∉ 49..99` |
| Read fan sensor *i* | `AwccArg.FanSensorAt(f, i)` | `((i & 0xFF) << 16) \| ((f & 0xFF) << 8) \| 0x02` | throws if `f ∉ 49..99`; `i ∉ 0..255` throws with message `sensor index must fit in 8 bits (0..255).` |
| Set fan duty | `AwccArg.FanSpeed(f, spd)` | `clamp8(spd) << 16 \| ((f & 0xFF) << 8) \| 0x02` | `clamp8`: `spd <= 0 ⇒ 0`, `spd >= 255 ⇒ 255`, else `spd` |
| Set thermal mode | `AwccArg.ThermalModeArg(mode)` | `(((uint)mode & 0xFF) << 8) \| 0x01` | never throws |

- `RequireSensor` / `RequireFan` throw `ArgumentOutOfRangeException(name, value, $"id must be in range {first}..{last}.")` — i.e. `"id must be in range 1..48."` / `"id must be in range 49..99."`.
- `TrySensorTemperature` / `TryFanSpeed` are the non-throwing variants; on failure they set `arg = 0` and return `false`. `TryFanSpeed` still uses the same clamp.
- Selector 6 = RPM% was implemented upstream but never used by the upstream UI. Real G15 returns `0xFFFFFFFE` for it.

### 2.1 Mode values and naming

| Enum | Value | Upstream app used? |
|---|---|---|
| `Custom` | 0 | ✅ |
| `Quiet` | 150 | — |
| `Balanced` | 151 | ✅ |
| `Performance` | 152 | — |
| `FullSpeed` | 153 | — |
| `UsttBalanced` | 160 | ✅ (patch for 151) |
| `UsttPerformance` | 161 | — |
| `UsttCool` | 162 | — |
| `UsttQuiet` | 163 | — |
| `UsttFullSpeed` | 164 | — |
| `UsttBatterySaver` | 165 | — |
| `GMode` | 171 | ✅ |

`ThermalModes` helpers (exact strings):

| Call | Result |
|---|---|
| `UserSelectable` | `[Custom, Balanced, GMode]` (order matters — legacy segmented control order) |
| `TryParseLegacy(null/""/"  ")` | `false`, `mode = Balanced` |
| `TryParseLegacy("Balanced")` | `true`, Balanced |
| `TryParseLegacy("G_Mode" / "GMode" / "G Mode")` | `true`, GMode |
| `TryParseLegacy("Custom")` | `true`, Custom |
| `TryParseLegacy(anything else)` | `false`, `mode = Balanced` |
| `IsUserSelectable` | true iff Custom/Balanced/GMode |
| `ToDisplayName` | `"Custom"`, `"Balanced"`, `"G Mode"`, else `mode.ToString()` |
| `ToLegacyName` | `"G_Mode"` for GMode, else `mode.ToString()` |

`text.Trim()` is applied before the switch; matching is `Ordinal`/case-sensitive.

### 2.2 Return-value semantics (`AwccResult`)

| Raw value | Read path | Write path |
|---|---|---|
| `0xFFFFFFFF` (`Invalid`) | invalid ⇒ `null` | failure |
| `0xFFFFFFFE` (`Unsupported`) | invalid ⇒ `null` (real G15 returns this for selector 6) | failure |
| `0` | valid value `0` — **do not** treat as failure | **success** |
| any other `uint` | value = `unchecked((int)raw)` | failure (only 0 = success) |

`TryGetValue` only rejects `0xFFFFFFFF`; callers **must** test `IsUnsupported(raw)` first
(`AwccDevice.ReadLocked` does). `unchecked((int)raw)` means values above `int.MaxValue` become negative —
`ReadTemperature` filters those, `ReadFanRpm` does **not** (see §5).

`TryNormalize(object? variant, out uint raw)` — used on COM variants; exact rules:

| Variant runtime type | Result |
|---|---|
| `null` | `false`, `raw = Invalid` |
| `uint` | value as-is, `true` |
| `int` | `unchecked((uint)i)`, `true` |
| `short` / `ushort` / `byte` | zero-extended/`unchecked`, `true` |
| `long` in `[int.MinValue, int.MaxValue]` | `unchecked((uint)(int)l)`, `true` |
| `long` outside that range | `false`, `Invalid` |
| `string` parseable by `uint.TryParse(s, NumberStyles.Integer, InvariantCulture)` | parsed, `true` |
| `string` not parseable | `false`, `Invalid` |
| anything else (incl. `bool`) | `false`, `Invalid` |

---

## 3. Real WMI backend — exact call sequence

### 3.1 Open (`ComWbemSession.TryOpen`)

1. `Type.GetTypeFromProgID("WbemScripting.SWbemLocator")`.
   `null` ⇒ `error = "WbemScripting.SWbemLocator 未注册(系统组件缺失或 WMI 服务未启动)。"`, return `null`.
2. `locator.ConnectServer(".", "root\\WMI")` — i.e. local machine, namespace `root\WMI`.
3. `service.Security_.ImpersonationLevel = 3` (Impersonate).
4. `service.ExecQuery("SELECT * FROM AWCCWmiMethodFunction")`.
5. `count = (int)set.Count`; if `count <= 0` ⇒
   `error = $"WMI 类 {Namespace}:{WmiClassName} 没有实例:驱动未安装、机型不支持,或当前不是管理员。"`,
   i.e. the rendered text is
   `WMI 类 root\WMI:AWCCWmiMethodFunction 没有实例:驱动未安装、机型不支持,或当前不是管理员。`, return `null`.
6. `instance = set.ItemIndex(0)` (first/only instance); `path = (string)instance.Path_.Path`.
7. `error = null`; session holds `_instance` **and** `_instancePath`.
8. Any caught `Exception ex` ⇒ `error = $"连接 WMI 失败:{ex.Message}"`, return `null`.

**Hard-won constraints (must be replicated):**

- **Never** re-fetch the object via `service.Get(instance.Path_.Path)` — the local provider answers "not found"
  for the full path; the `ExecMethod_` must be invoked on the **query-result instance object itself**
  (`\\<machine>\root\WMI:AWCCWmiMethodFunction.InstanceName="ACPI\PNP0C14\AWCC_0"`).
- Method signature on the real machine is **`bool Thermal_Information(uint32 arg2, out uint32 argr)`**:
  the *return value* is a boolean success flag, the *data* is in the out-parameter `argr`.
  Reading `ReturnValue` as a number fails 100 % on this machine.
- `inst.ExecMethod_(methodName, inParams)` accepts **exactly two arguments**.
  `service.ExecMethod_(path, ...)` / 4-arg / 5-arg forms all fail locally.
- Instance query without admin rights is **denied** (exception), not an empty set. Local calls take **10–15 ms** each.
- All calls must run on a background/STA thread, never the UI thread, and be serialised.
  Measured: `Thermal_Information(sensor 1)` 12.4–14.5 ms, `GetFanSensors(fan 50)` 10.2–15.3 ms.

`IsOpen` = `!_disposed && _instancePath.Length > 0` (i.e. always true once opened, until `Dispose`).

### 3.2 In-parameter name discovery

Two tables, order matters:

```csharp
FallbackInParamNames = ["arg2", "arg", "Arg0", "Argument"];     // real machine: "arg2"
OutValueNames        = ["argr", "arg1", "ReturnValue"];         // real machine: "argr"
```

`GetInParameterName(methodName)`:

1. If `_inParamNames` (`ConcurrentDictionary<string,string?>`, `Ordinal`) contains the key ⇒ return cached value
   (**including a cached `null`** — a failed discovery is never retried within the session).
2. Otherwise `method = _instance.Methods_.Item(methodName)`, `properties = method.InParameters.Properties_`,
   then `FirstPropertyName(properties)`, then cache the result (possibly `null`).
3. If that throws `ex` ⇒ `LastError = $"读取 {methodName} 入参名失败:{ex.Message}"`, and the `null` is cached anyway.

`FirstPropertyName(properties)` — **index enumeration first, candidate probes second**:

```csharp
try {
    int count = (int)properties.Count;
    for (int i = 0; i < count; i++)
        if (properties.ItemIndex(i).Name is string name && name != "")
            return name;                       // real machine -> "arg2"
} catch { /* some COM bindings don't expose ItemIndex */ }

foreach (candidate in FallbackInParamNames)    // "arg2","arg","Arg0","Argument"
    try { if (properties.Item(candidate) is not null) return candidate; } catch { }

return null;
```

### 3.3 Invoke (`TryInvoke`)

```
raw = 0xFFFFFFFF
if (!IsOpen)                      -> LastError = "session is not open"; return false
parameterName = GetInParameterName(methodName)
foreach candidate in Candidates(parameterName):          # discovered first, then fallbacks, deduped by Ordinal
    try:
        method   = _instance.Methods_.Item(methodName)
        inParams = method.InParameters.SpawnInstance_()
        inParams.Properties_.Item(candidate).Value = arg          # uint
        outParams = _instance.ExecMethod_(methodName, inParams)   # EXACTLY 2 args
        if (!TryReadOutValue(outParams, out raw)):
            raw = 0xFFFFFFFF
            LastError = $"{methodName}({candidate}) 出参无法解析(ReturnValue/argr)。"
            return false                # NOTE: no further candidates are tried
        LastError = null
        return true
    catch (Exception ex):
        LastError = $"{methodName}({candidate}) 调用失败:{ex.Message}"   # try next candidate
raw = 0xFFFFFFFF
return false
```

`Candidates(discovered)` = `discovered` (if non-empty) followed by every `FallbackInParamNames` entry
not string-equal (`Ordinal`) to `discovered`.

Important asymmetry: an *unparseable out value* aborts immediately, while an *exception* advances to the next
candidate. After exhaustion `raw = 0xFFFFFFFF` and `LastError` holds the last exception text.
`LastError` is `null` only on success; it is never cleared by anything else.

### 3.4 Reading the out value (`TryReadOutValue`)

```
if (outParams is null) return false
properties = outParams.Properties_

foreach name in ["argr", "arg1", "ReturnValue"]:
    try:
        value = properties.Item(name).Value
        if (value is bool) continue                 # ReturnValue is the success flag, never data
        if (AwccResult.TryNormalize(value, out parsed)) { raw = parsed; return true }
    catch: continue                                  # property absent -> next candidate

# fallback: enumerate all out properties, first non-bool integer wins
try:
    for i in 0 .. (int)properties.Count - 1:
        value = properties.ItemIndex(i).Value
        if (value is bool) continue
        if (AwccResult.TryNormalize(value, out parsed)) { raw = parsed; return true }
catch: /* keep Invalid */

return false
```

Subtlety: `properties.Item("ReturnValue")` succeeds for a boolean and is skipped by the `is bool` guard, so the
enumeration fallback also skips it. A boolean **never** becomes a value.

### 3.5 Dispose

Idempotent (`_disposed` flag); calls `Marshal.FinalReleaseComObject(_instance)` inside `try/catch {}`.
The local/service COM objects are not explicitly released (only the instance). Failures are swallowed —
"COM 释放失败不影响退出".

### 3.6 `ComAwccChannel` — method name mapping (`GetMethodName`)

| `AwccMethod` (Core enum) | WMI method string |
|---|---|
| `ThermalInformation` (0) | `"Thermal_Information"` |
| `FanSensors` (1) | `"GetFanSensors"` |
| `ThermalControl` (2) | `"Thermal_Control"` |

Anything else ⇒ `throw new ArgumentOutOfRangeException(nameof(method), method, "unknown AwccMethod")`.

`TryInvoke(method, arg, out raw)` = `_session.TryInvoke(GetMethodName(method), arg, out raw)`.
`IsOpen`/`LastError` are pure pass-throughs to the session. `TryOpen(out error)` = `ComWbemSession.TryOpen`
(wrapping the session in `ComAwccChannel`, or `null`). `FromSession` is a test/diagnostic injector.
`Dispose()` = `_session.Dispose()` (which frees the COM instance).

> `IAwccChannel` itself only declares `TryInvoke` + `IsOpen`. `ComAwccChannel.LastError`,
> `UnavailableAwccChannel.Reason/LastError` are extra members; `AwccDevice` never reads them.

---

## 4. `AwccDevice` — semantics, numbers, exact state machine

### 4.1 Tunables and defaults

| Name | Default | Meaning |
|---|---|---|
| `DegradeAfterFailures` | `2` | consecutive transport failures ⇒ `Degraded` |
| `UnavailableAfterFailures` | `10` | consecutive transport failures ⇒ `Unavailable` |
| `RecoveryProbeInterval` | `30 s` | min spacing of calls while `Unavailable` |
| `MinPlausibleTempC` | `-40` | lower bound of a usable temperature |
| `MaxPlausibleTempC` | `150` | upper bound of a usable temperature |
| initial `_health` | `Unknown` | |
| initial `_lastProbeAt` | `TimeSpan.MinValue` | sentinel; unreachable in practice (see §12) |

### 4.2 Read paths (all lock `_gate`)

| Method | Validation cluster | Value accepted? | Notes |
|---|---|---|---|
| `ReadTemperature(s)` | `IsValidSensor(s)` ⇒ `null` (no WMI call) | transport ok **and** `!IsUnsupported(raw)` and int in `[-40,150]` | Real G15 returns `0` when the dGPU is powered off — **0 is valid**, must not be nulled |
| `ReadFanRpm(f)` | `IsValidFan(f)` ⇒ `null` | transport ok **and** `!IsUnsupported(raw)`; **no range check** | `unchecked((int)raw)` may be negative for raw > `int.MaxValue`; still returned |
| `ReadFanRpmPercent(f)` | `IsValidFan(f)` ⇒ `null` | value must be `int p && p >= 0` | memoised unsupported set (below) |
| `ReadFanSensorCount(f)` | `IsValidFan(f)` ⇒ `null` | transport ok and not unsupported | count `<= 0` is filtered by callers |
| `ReadFanSensorAt(f, i)` | `IsValidFan(f)` and `i ∈ 0..255` ⇒ else `null` | transport ok and not unsupported | index beyond count is not validated here; driver returns `0xFFFFFFFF` |

`ReadFanRpmPercent` memo (`_unsupportedPercentFans`, `HashSet<int>` under `_gate`):

```csharp
lock (_gate) { if (_unsupportedPercentFans.Contains(fanId)) return null; }   // no WMI call at all
int? value = ReadValue(ThermalInformation, FanRpmPercent(fanId));
if (value is int percent and >= 0) return percent;
lock (_gate) { if (_health == ChannelHealth.Ok) _unsupportedPercentFans.Add(fanId); }
return null;
```

- The memo is **only** added while `Health == Ok` (so an unsupported result observed while `Degraded`/`Unknown`/
  `Unavailable` does not stick).
- Memo is keyed per fanId, never cleared, never invalidated by recovery.
- Real-machine reason: selector 6 returns `-2` (`0xFFFFFFFE`) on every tick; memo avoids 2 wasted WMI calls/tick.

### 4.3 Write paths

`SetMode(ThermalMode mode)` — holds `_gate`, includes the USTT(160) probe:

```
if mode == Balanced:
    if _usttBalancedWorks is null:
        if WriteLocked(ThermalControl, ThermalModeArg(UsttBalanced)):    # write 160
            _usttBalancedWorks = true
            return true                     # ← single write; upstream wrote 160 twice, we do not
        _usttBalancedWorks = false          # also on transport failure: never retried in this process
    else if _usttBalancedWorks == true:
        return WriteLocked(ThermalControl, ThermalModeArg(UsttBalanced))
    # _usttBalancedWorks == false ⇒ fall through to 151
return WriteLocked(ThermalControl, ThermalModeArg(mode))
```

Consequences to preserve:

1. Probe success ⇒ exactly **one** hardware write (160) — deliberately fewer writes than the upstream
   `print("Balanced mode patch: ")` flow, which wrote 160 again after the probe.
2. Probe failure (transport **or** non-zero return) ⇒ `_usttBalancedWorks = false` permanently, then the same
   call immediately writes 151 (two transport attempts inside one `SetMode`).
3. `UsttBalancedWorks` is only ever set inside the `Balanced` branch; other modes leave it `null`.
4. `SetMode` is idempotent only in the sense that it always writes; no "already in this mode" short-circuit here.

`SetFanSpeed(fanId, speed)`:

```
if (!IsValidFan(fanId)) return false;            # no channel call, no stats
arg = AwccArg.FanSpeed(fanId, speed)             # 8-bit clamp, §2
lock (_gate) return WriteLocked(ThermalControl, arg)
```

### 4.4 Locked primitives

```
ReadLocked(method, arg):
    if (!CanCallLocked(probe: true))  return null          # suppressed; NOT counted as a read
    ok  = _channel.TryInvoke(method, arg, out raw)
    RegisterCallLocked(ok, isWrite: false)
    if (!ok || IsUnsupported(raw))    return null
    return TryGetValue(raw, out v) ? v : null

WriteLocked(method, arg):
    if (!CanCallLocked(probe: false)) return false         # suppressed; NOT counted as a write
    ok  = _channel.TryInvoke(method, arg, out raw)
    RegisterCallLocked(ok, isWrite: true)
    return ok && IsSuccess(raw)                            # raw == 0
```

Health gating (`CanCallLocked`):

```
if (_health != Unavailable) return true
now = _clock.Now
if ((now - _lastProbeAt) < RecoveryProbeInterval) return false
_lastProbeAt = now
return probe                     # writes are refused here, BUT they still consumed the probe window
```

⚠ Behavioural bug to mirror-or-fix consciously: while `Unavailable`, a **write** attempt after the interval
stamps `_lastProbeAt` and returns `false`, so the following read is blocked for another 30 s.

Failure accounting (`RegisterCallLocked`):

```
if isWrite _writes++ else _reads++
if (ok) { _consecutiveFailures = 0; _health = Ok; return; }   # _lastError is NOT cleared
_failures++; _consecutiveFailures++;
if (_consecutiveFailures >= UnavailableAfterFailures) { _health = Unavailable; _lastProbeAt = _clock.Now; }
else if (_consecutiveFailures >= DegradeAfterFailures)  _health = Degraded;   # 2..9
_lastError = $"transport failure x{_consecutiveFailures}"      # e.g. "transport failure x3"
```

Notes: only **transport** failures (`ok == false`) count. `0xFFFFFFFF` / `0xFFFFFFFE` results are *not* failures
(they return `null` / `false` but leave the counters untouched and never change health).
`Health` transitions monotonic-on-success only: any success sets `Ok`. Health starts `Unknown` and is *not*
`Ok` until the first successful call. `AwccDevice.LastError` therefore lingers after recovery and is exactly
what the diagnostics report prints as "通道最后错误".

State machine (per transport result):

```
Unknown --success--> Ok
Ok      --fail x1--> Ok            (1 < DegradeAfterFailures)
Ok      --fail x2--> Degraded
Degraded--fail x9--> Degraded      (2..9)
any     --fail x10-> Unavailable   (also stamps _lastProbeAt)
Unavailable --(<30s)--> calls suppressed (reads return null, writes false, not counted)
Unavailable --(≥30s, read)--> one probe allowed; success ⇒ Ok, fail ⇒ stays Unavailable (counter grows)
```

### 4.5 Recovery probe

```csharp
public bool TryRecover()
{
    lock (_gate)
    {
        if (_health != ChannelHealth.Unavailable) return true;      // nothing to recover
        return ReadLocked(ThermalInformation, AwccArg.SensorTemperature(AwccIds.KnownCpuSensor)) is not null;
    }
}
```

i.e. only when `Unavailable`; probes sensor `1` (CPU) read-only; `true` only if a plausible temperature came back
(and, implicitly, only if the 30 s window permitted the call).

### 4.6 Stats, locking, disposal

- `SnapshotStats()` returns `(Reads, Writes, Failures, Health, UsttBalancedWorks)` under `_gate`.
  `Reads`/`Writes` count **attempts that reached the channel** (suppressed calls are not counted).
  `Failures` counts cumulative transport failures only.
- Thread-safety model: one `readonly object _gate` (C# `lock`) guards every public member and every
  `_consecutiveFailures` / `_health` / `_lastProbeAt` / `_lastError` / `_usttBalancedWorks` /
  `_unsupportedPercentFans` access. The COM object is **not** thread-safe; the device lock is the only
  serialisation point. Property getters lock too (cheap, 1 Hz traffic).
- `Dispose()` ⇒ `_channel.Dispose()`. No flag; `AwccDevice` is usable no more after that but nothing prevents calls.
- Constructor throws `ArgumentNullException` for `channel`/`clock`.

---

## 5. Fan discovery (49..99 scan)

```csharp
public static IReadOnlyList<FanDescriptor> Discover(AwccDevice device, FanRoleHints? hints = null)
{
    var fans = new List<FanDescriptor>(4);
    for (int fanId = 49; fanId <= 99; fanId++)                      // 51 iterations
    {
        int? count = device.ReadFanSensorCount(fanId);              // GetFanSensors, selector 1
        if (count is null or <= 0) continue;                        // not a fan on this machine
        int sensorCount = Math.Min(count.Value, MaxSensorsPerFan);  // cap 16
        var sensors = new List<int>(sensorCount);
        for (int i = 0; i < sensorCount; i++)                       // GetFanSensors, selector 2
        {
            int? sensor = device.ReadFanSensorAt(fanId, i);
            if (sensor is int id && id > 0) sensors.Add(id);         // only > 0; no upper bound
        }
        fans.Add(new FanDescriptor(fans.Count, fanId, sensors, FanRole.Unknown, FanRoleSource.None));
    }
    return FanRoleResolver.Resolve(fans, hints);                     // hints == null ⇒ Default
}
```

| Fact | Value |
|---|---|
| fan range | `49..99` inclusive (51 calls minimum) |
| `MaxSensorsPerFan` | `16` (defends against garbage counts / infinite loop) |
| sensor inclusion rule | `id > 0` only (an id like `200` is accepted; validity is not re-checked) |
| `Index` | running index in the accepted list (`0`, `1`, …) = discovery order |
| fan accepted when | `count` is not `null` and `> 0` — a fan with `count > 0` but all readings `<= 0` is still emitted with `SensorIds = []` |
| calls per fan | `1 + min(count,16)` |
| real G15 result | `fan50 → [1]` (CPU), `fan51 → [6]` (GPU), 48 other ids invalid ⇒ 101 reads total in the probe |
| cost | ~0.9–1.0 s on real hardware (10–15 ms/call); this is why the topology cache exists |

---

## 6. Role resolution

Priority: **sensor evidence > machine hint table**; conflict ⇒ `Unknown` (never guess).

Hint table (`FanRoleHints.Default`):

| fanId (dec) | fanId (hex) | role |
|---|---|---|
| 50 | `0x32` | `Cpu` |
| 51 | `0x33` | `Gpu` |

(All other ids unknown. `FanRoleHints.Empty` = empty table. The upstream `wmi-test.py`
`CPU_FAN_ID = 0x33 / GPU_FAN_ID = 0x32` is **inverted** on the real G15; the old table caused both fans to be
`Conflict → Unknown`.)

`ResolveOne(fan, hints)` truth table:

| sensor role | hint present? | hint role | result role | result source |
|---|---|---|---|---|
| `Unknown` | no | — | `Unknown` | `None` |
| `Unknown` | yes | any | hint role | `Hint` |
| `Cpu` | no | — | `Cpu` | `Sensor` |
| `Gpu` | no | — | `Gpu` | `Sensor` |
| `Cpu` | yes | `Cpu` | `Cpu` | `Sensor` |
| `Cpu` | yes | `Gpu` | `Unknown` | `Conflict` |
| `Gpu` | yes | `Cpu` | `Unknown` | `Conflict` |

`RoleFromSensors(ids)`:

```
if ids.Count == 0 -> Unknown
primary = RoleFromSingleSensor(ids[0])          # the primary sensor is what fan temperature uses
if primary != Unknown -> primary
scan all ids: hasCpu |= (id==1); hasGpu |= (id==6)
hasCpu && !hasGpu -> Cpu
hasGpu && !hasCpu -> Gpu
otherwise -> Unknown                            # includes both-present and neither-present
```

`RoleFromSingleSensor(id)`: `1 ⇒ Cpu`, `6 ⇒ Gpu`, else `Unknown` (i.e. `AwccIds.KnownCpuSensor` /
`KnownGpuSensor`).

`FanDescriptor.DisplayName` ⇒ `"CPU"`, `"GPU"`, or `"Fan {Index+1}"`.
`FanDescriptor.PrimarySensorId` ⇒ first `SensorIds[0]`, else `null`. Fan temperature = that sensor's temperature
(upstream behaviour).

Real G15 outcome: `fan50 → [1] → Cpu` via `Sensor`; `fan51 → [6] → Gpu` via `Sensor`.

---

## 7. Fan topology cache

### 7.1 Core (`FanTopologyCache`)

- `FanTopologyEntry(int FanId, IReadOnlyList<int> SensorIds)` — order = discovery order.
- `Capture(fans)` ⇒ entries `(fan.FanId, fan.SensorIds.ToArray())`, preserving list order.
- `Restore(entries, hints)`:
  - skip entry when `FanId <= 0`;
  - keep only `sensor > 0` (order preserved);
  - `Index = position in the restored list`;
  - role/source start as `Unknown/None`, then `FanRoleResolver.Resolve(fans, hints)` (`hints == null` ⇒ `Default`);
  - throws `ArgumentNullException` on null entries.
- `Matches(device, entries)`:
  - `entries.Count == 0` or `> 8` ⇒ `false`;
  - per entry: `ReadFanSensorCount(fanId)` must be non-null and `> 0`, else `false`;
  - reads `min(count,16)` sensors, keeps `> 0`, then requires
    `actual.SequenceEqual(entry.SensorIds.Where(id => id > 0))` — **order-sensitive**, must be identical;
  - first mismatch ⇒ `false`; all pass ⇒ `true`.
  - cost `Σ (1 + min(count,16))` read calls; on the real G15 that is 4 calls (2 fans × (1+1)) vs 51+.

### 7.2 Persistence (`FanTopologyStore`, layer `TccG15.App.Devices`)

File: `<data dir>/fans.json` (HostRuntime: `Path.Combine(_dataDirectory, "fans.json")`;
data dir default `%APPDATA%\TccG15Modern`, overridable via `TCCG15_DATA_DIR`).

```json
{
  "version": 1,
  "fans": [
    {
      "fanId": 50,
      "sensors": [
        1
      ]
    },
    {
      "fanId": 51,
      "sensors": [
        6
      ]
    }
  ]
}
```

(The layout above is the actual `WriteIndented = true` output; only the field names/casing and the
`version`/`fans`/`fanId`/`sensors` shape matter for compatibility. Property order in the document is
`version` then `fans`, and per entry `fanId` then `sensors`.)

- `JsonSerializerOptions`: `JsonNamingPolicy.CamelCase`, `WriteIndented = true`.
- `TryLoad`: missing file ⇒ `null`; deserialize error / `fans` missing-or-empty ⇒ `null`; skip entries with
  `fanId <= 0` or `sensors == null`; returns `null` if nothing survives; catches
  `IOException | UnauthorizedAccessException | JsonException | NotSupportedException`.
- `Save`: creates the parent directory, writes serialized document; silently swallows
  `IOException | UnauthorizedAccessException | NotSupportedException` ("缓存写不了不影响启动").
- `version` is written as `1` and **never validated on load**.
- Host startup flow (`HostRuntime.LoadOrDiscoverFans`):
  1. `cached = _cli.RescanFans ? null : FanTopologyStore.TryLoad(path)` (CLI rescan bypasses the cache);
  2. if `cached is { Count: > 0 }` and `FanTopologyCache.Matches(_device, cached)` ⇒
     log `风扇拓扑缓存命中({n} 个):{path}` and `Restore(cached)`;
  3. else full `FanDiscovery.Discover(_device)`; if non-empty ⇒ `Save(Capture(discovered))` and log
     `风扇扫描完成,已缓存 {n} 个风扇:{path}`.

---

## 8. NVML (`NvmlGpu`)

Purpose: the real G15's AWCC does not expose a usable GPU temperature — `Thermal_Information(selector 6)`
returns a constant `0` while `nvidia-smi` shows 49.9 ℃. GPU temperature therefore comes from the NVIDIA driver;
failure is silent.

### 8.1 DLL candidate paths (tried in this order, `NativeLibrary.TryLoad`)

1. `"nvml.dll"` (bare name: default DLL search order)
2. `%ProgramFiles%\NVIDIA Corporation\NVSMI\nvml.dll`
3. `%ProgramFiles%\NVIDIA Corporation\NVIDIA app\nvml.dll`
4. `%ProgramFiles(x86)%\NVIDIA Corporation\NVSMI\nvml.dll` — only if `ProgramFilesX86` is non-empty
5. `%SystemDirectory%\nvml.dll` (`Environment.SystemDirectory` = `C:\Windows\System32`)
6. `%System%\nvml.dll` (`SpecialFolder.System`, effectively the same directory — duplicate on purpose as a fallback)

First successful load wins; if none load: `error = "找不到 nvml.dll（未安装 NVIDIA 驱动或非 N 卡机型）。"`
(note the full-width parentheses) and return `null`. The loaded library handle is **never freed**.

### 8.2 Exported functions (all `[UnmanagedFunctionPointer(CallingConvention.Cdecl)]`)

| Export | Delegate | Signature |
|---|---|---|
| `nvmlInit_v2` | `int nvmlInit_v2()` | no args |
| `nvmlShutdown` | `int nvmlShutdown()` | no args |
| `nvmlDeviceGetHandleByIndex_v2` | `int (uint index, out IntPtr device)` | index always `0` |
| `nvmlDeviceGetTemperature` | `int (IntPtr device, uint sensorType, out uint temperature)` | `sensorType = 0` (core temp) |
| `nvmlDeviceGetName` | `int (IntPtr device, byte[] name, uint length)` | buffer 96 bytes |

`NVML_SUCCESS = 0`. `Bind<T>` uses `NativeLibrary.TryGetExport`, and throws `EntryPointNotFoundException(name)`
when missing, then `Marshal.GetDelegateForFunctionPointer<T>`.

### 8.3 Open flow (`TryOpen(out error)`)

1. Load DLL from candidates (above). None ⇒ error string, `null`.
2. Bind all five exports (any missing ⇒ `EntryPointNotFoundException`).
3. `init()` != 0 ⇒ `error = "nvmlInit_v2 初始化失败。"`, `null` (**no** `nvmlShutdown` is called in this branch).
4. `getHandle(0, out device)` != 0 **or** `device == 0` ⇒ `error = "NVML 取不到第 0 号显卡句柄。"`, call
   `shutdown()`, `null`.
5. Read name (see below) — failure only leaves `Name == null`, opening still succeeds.
6. Return instance holding the five delegates, the device handle and the name.

Exception path (`DllNotFoundException | EntryPointNotFoundException | InvalidOperationException`) ⇒
`error = "加载 NVML 失败:" + ex.Message`, then `TryShutdownIfInitialized(library)`
(re-binds `nvmlShutdown` from the raw handle and calls it, swallowing everything), `null`.
Other exception types are **not** caught.

### 8.4 Name read

```csharp
var buffer = new byte[96];
if (getName(device, buffer, 96) != 0) return null;
int length = Array.IndexOf(buffer, (byte)0);   // first NUL
if (length < 0) length = buffer.Length;        // no NUL at all ⇒ whole buffer
string name = Encoding.UTF8.GetString(buffer, 0, length).Trim();
return name.Length == 0 ? null : name;         // trimmed empty ⇒ null
```

Read **once** at open; never refreshed.

### 8.5 Temperature read

```csharp
if (_disposed) return null;
try {
    if (_getTemperature(_device, 0, out uint t) != 0) return null;
    int value = unchecked((int)t);
    return value is >= -40 and <= 150 ? value : null;    // same plausibility window as AWCC
} catch (DllNotFoundException or EntryPointNotFoundException or BadImageFormatException) { return null; }
```

No caching inside `NvmlGpu` (one driver call per `ReadTemperature()`); the handle index is always 0; there is no
device-count enumeration and no per-device selection.

### 8.6 Dispose

Idempotent `_disposed` flag; `shutdown()` in `try/catch {}` (swallow); `_device = IntPtr.Zero`.
The DLL handle is leaked (never `FreeLibrary`). `ReadTemperature` after dispose ⇒ `null`.

### 8.7 Call-site behaviour (needed for 1:1 behaviour)

Startup (`HostRuntime.CreateDevice`): `_gpuTemperature = NvmlGpu.TryOpen(out nvmlError)`, then
`GPU 温度源:AWCC({nvmlError})` when null, else `GPU 温度源:NVML({Name ?? "未知型号"})`.
No dialog, no UI alarm — silent fallback.

Sampling (`ThermalSession.ReadGpuTemperature`, `GpuFallbackAfterMisses = 3`):

```
if (source == null)                 return Sanitize(ReadFanTemperature(GpuFan))     # AWCC path
value = source.ReadTemperature()
if (value is int t) { _lastGpuTemp = t; _gpuReadMisses = 0; return t; }
_gpuReadMisses++
if (_gpuReadMisses < 3)             return _lastGpuTemp                            # keep last good value
return Sanitize(ReadFanTemperature(GpuFan))                                        # AWCC fallback
Sanitize(int? v) => (v is int t && t > 0) ? t : null                               # AWCC 0℃ is "no data"
```

So: NVML first, up to 3 consecutive misses served from the last good NVML value, then AWCC fan-sensor
temperature (>0 only), else `null`.

---

## 9. Simulated channel (`SimulatedAwccChannel`) — exact behaviour

Default options: `StandardTwoFans = true`, `TemperatureInvalid = false`, `TransportFailure = false`,
`TemperatureFromSpeed = null`, `RecordCalls = true`.

Constructor:

- `_fans[50] = [1]` (`AwccIds.KnownCpuSensor`), `_fans[51] = [6]` (`AwccIds.KnownGpuSensor`) when `StandardTwoFans`.
- default `TemperatureProvider`: `1 ⇒ 55`, `6 ⇒ 48`, anything else ⇒ `null` (⇒ raw `0xFFFFFFFF`).
- default `RpmProvider`: `(_, speed) => 1000 + speed * 40` (duty 0 ⇒ 1000 RPM, 120 ⇒ 5800, 255 ⇒ 11200).

State: `Dictionary<int,int[]> _fans`, `Dictionary<int,int> _fanSpeedPercent`, `List<(AwccMethod,uint)> _calls`,
`Invocations` counter, nullable `CurrentMode`.

`TryInvoke`:

```
Invocations++                                     # counts even transport failures
if (Options.RecordCalls) _calls.Add((method, arg))
if (Options.TransportFailure) { raw = 0xFFFFFFFF; return false; }    # no dispatch, no state change
raw = Dispatch(method, arg); return true;         # a "successful" transport even for invalid results
```

`Dispatch` decodes `selector = arg & 0xFF`, `id = (arg >> 8) & 0xFF`, `id2 = (arg >> 16) & 0xFF`, then:

| method | selector | result |
|---|---|---|
| `ThermalInformation` | 4 | `ReadTemperature(id)`: `TemperatureInvalid ⇒ 0xFFFFFFFF`; else `TemperatureProvider(id)` as `uint`, or `0xFFFFFFFF` when `null` |
| `ThermalInformation` | 5 | `ReadFanRpm(id)`: unknown fan ⇒ `0xFFFFFFFF`; else `(uint)RpmProvider(fanId, speed)` where `speed = _fanSpeedPercent.get(fanId, 0)` |
| `ThermalInformation` | 6 | `ReadFanRpmPercent(id)`: known fan **and** duty recorded ⇒ `(uint)duty`; otherwise **`0`** (not invalid) |
| `ThermalInformation` | other | `0xFFFFFFFF` |
| `FanSensors` | 1 | known fan ⇒ `(uint)sensors.Length`; unknown ⇒ `0xFFFFFFFF` |
| `FanSensors` | 2 | known fan and `id2 < sensors.Length` ⇒ `(uint)sensors[id2]`; else `0xFFFFFFFF` |
| `FanSensors` | other | `0xFFFFFFFF` |
| `ThermalControl` | 1 | `ApplyMode(id)`: `CurrentMode = (ThermalMode)(byte)modeValue` (no validation), return `0` |
| `ThermalControl` | 2 | `ApplyFanSpeed(id, id2)`: unknown fan ⇒ `1`; else `_fanSpeedPercent[id] = id2`, return `0` |
| `ThermalControl` | other | `1` |
| other method | — | `0xFFFFFFFF` |

⚠ `TemperatureFromSpeed`: in `ReadFanRpm` the configured callback is invoked with the current duty and its
**return value is discarded** (`_ = Options.TemperatureFromSpeed(speed);`). It is a side-effect hook only —
a Rust simulator must not let it alter the returned RPM.

Other members: `SetFan(fanId, params int[] sensorIds)` overwrites the sensor list; `ClearFans()` empties `_fans`;
`FanSpeedPercent` is the live duty dictionary (read-only view); `CurrentMode` stays `null` until a selector-1
`Thermal_Control` arrives; `IsOpen` is always `true`; `Dispose()` is a no-op. `Calls` is the raw call log
(not reset), used by tests to assert "did we write the hardware / how many times".

HostRuntime `--simulate` additionally replaces `TemperatureProvider` with a sine-wave generator
(log: `使用模拟硬件通道(--simulate):温度按正弦波生成。`); the details of that lambda live in the AppHost, not here.

### 9.1 Companion: `SimulatedWbemSession` (unit-test WMI double)

- Defaults: `Thermal_Information ⇒ (true, 50)`, `GetFanSensors ⇒ (true, 0)`, `Thermal_Control ⇒ (true, 0)`.
- `InParameterNames` = all three methods → `"arg"` (deliberately *not* `arg2`, to exercise the fallback path).
- `TryInvoke` records `(method, arg)` **first**, then: closed ⇒ `raw = 0`, `LastError = "session closed"`,
  `false`; unregistered method ⇒ `raw = 0`, `LastError = $"method '{methodName}' not simulated"`, `false`;
  handler ⇒ `raw = value`, `LastError = "simulated transport failure"` if `!ok`; returns `ok`.
- `Dispose()` ⇒ `IsOpen = false`.
- Compared to the real session: failure `raw` is `0`, not `0xFFFFFFFF`; `LastError` is a settable property.

---

## 10. Always-failing channel and admin check

`UnavailableAwccChannel` (used when the real channel cannot open, so the app still starts):

| Member | Value |
|---|---|
| ctor | `UnavailableAwccChannel(string? reason = null)`; `Reason = reason ?? "AWCC WMI 通道不可用"` |
| `IsOpen` | `false` |
| `LastError` | `Reason` |
| `TryInvoke` | sets `raw = 0xFFFFFFFF`, returns `false`, touches nothing |
| `Dispose` | no-op |

`AdminCheck.IsAdministrator()`: P/Invoke `shell32.dll` `bool IsUserAnAdmin()` with
`SetLastError = true`, `[return: MarshalAs(UnmanagedType.Bool)]`. Returns `false` on
`DllNotFoundException` / `EntryPointNotFoundException`. Used only for reporting/gating; `HardwareProbe` receives
it via `ProbeOptions.IsAdministrator`.

---

## 11. HardwareProbe / diagnostics report

### 11.1 `HardwareProbe.Run` algorithm

```
ArgumentNullException.ThrowIfNull(channel); options ??= new ProbeOptions();
device  = new AwccDevice(channel, new StopwatchClock())        # fresh health state, Reads/Writes/Failures = 0
fans    = []
sensors = []
error   = null
opened  = channel.IsOpen                                       # sampled BEFORE anything else
try {
    if (!opened) error = "通道未打开。";
    else {
        fans.AddRange(FanDiscovery.Discover(device));          # §5: 51 count reads + per-fan sensor reads
        if (options.ScanSensors)                               # default true
            for (id = 1; id <= 48; id++)                       # SensorFirst..SensorLast inclusive
                sensors.Add(new SensorReading(id, device.ReadTemperature(id)));
    }
} catch (Exception ex) { error = ex.Message; }                 # partial fans/sensors are KEPT
latency      = MeasureLatency(channel, fans, sensors)          # always runs, even if !opened
inParamNames = options.InParameterNames is null ? {} : copy    # Ordinal dictionary
return new ProbeReport(options.IsAdministrator, opened, error, fans, sensors, inParamNames,
                       latency, device.SnapshotStats(), DateTimeOffset.Now);
```

Read-only guarantee: the probe **never** calls `Thermal_Control`; it does not change the mode or duty cycle.

`MeasureLatency(channel, fans, sensors)` — bypasses `AwccDevice` (so these calls are **not** in `DeviceStats`),
`iterations = 5` each:

1. `sensorId = 1`; override with the first sensor in `sensors` whose `TempC.HasValue`;
2. 5 × `channel.TryInvoke(ThermalInformation, AwccArg.SensorTemperature(sensorId))`, timed with
   `Stopwatch.GetTimestamp()` / `Stopwatch.GetElapsedTime()`, collect `TotalMilliseconds`;
   key: `$"Thermal_Information(sensor {sensorId})"`, value = `Median` = sorted `[n/2]` (with n=5 the 3rd value);
3. if `fans.Count > 0`: same 5 iterations with `channel.TryInvoke(FanSensors, AwccArg.FanSensorCount(fans[0].FanId))`,
   key `$"GetFanSensors(fan {fanId})"`; median as above.
4. `Median([])` returns `0`.

The latency dictionary is `Dictionary<string,double>` with no removals, so in practice it iterates in insertion
order (report prints `Thermal_Information` first, then `GetFanSensors`; .NET does not formally guarantee this).

### 11.2 `ProbeReport.ToMarkdown()` — exact layout

Uses `StringBuilder.AppendLine` (CRLF on Windows). Units: `℃` (U+2103), missing value `—` (em dash U+2014),
en dash in `### 传感器扫描(1–48)` (U+2013). Latency uses `"0.00"` with `InvariantCulture` + `" ms"`.
Fan id rendered as decimal **and** hex: `50(0x32)`; table column order:

```
## TCC-G15 硬件自检报告
<blank>
- 时间:{At:yyyy-MM-dd HH:mm:ss zzz}
- 管理员权限:{是 | **否**(硬件访问会被拒绝)}
- WMI 通道:{已打开 | **打开失败**}
- 错误:{Error}                        (only when Error non-empty)
- 读取 / 写入 / 失败:{Reads} / {Writes} / {Failures}
- USTT 平衡补丁(160):{未探测(只读模式不会写) | 可用 | 不可用,退回 151}
<blank>
### 方法入参名(用于 C# COM 调用)
<blank>
| 方法 | 入参名 |
|---|---|
| — | 未采集 |                          (when the dictionary is empty)
| `{method}` | `{name}` |               (per entry, insertion order)
| `{method}` | 未发现(将尝试 arg2/arg/Arg0) |   (entry whose value is null/empty)
<blank>
### 往返延迟
<blank>
| 调用 | 中位延迟 |
|---|---|
| — | 未采集 |                          (when empty)
| `{call}` | {ms:0.00} ms |              (per entry)
<blank>
### 风扇({Fans.Count} 个)
<blank>
> 没有发现任何风扇。请确认是否以管理员身份运行,以及机型是否支持。      (when Fans.Count == 0, no table)
| # | fanId | 角色 | 依据 | 关联传感器 | 首个传感器温度 |                       (otherwise)
|---|---|---|---|---|---|
| {Index+1} | {FanId}(0x{FanId:X2}) | {Role} | {RoleSource} | [{ids joined by ", "}] | {temp} |
<blank>
### 传感器扫描(1–48)
<blank>
- 有读数:{valid.Count}/{SensorScan.Count}
<blank>                                  (only when valid.Count > 0)
| sensorId | 温度 |
|---|---|
| {SensorId} | {TempC} ℃ |
```

Details:

- `Role` / `RoleSource` print the **enum member names**: `Cpu|Gpu|Unknown`, `Sensor|Hint|Conflict|None`.
- "首个传感器温度": for the fan's `PrimarySensorId`, scan `SensorScan` for that id with a value ⇒ `"{t} ℃"`,
  otherwise `—`.
- `valid` = `SensorScan.Where(s => s.TempC.HasValue)`; only these appear in the sensor table.
- The trailing `return sb.ToString()` keeps the final newline produced by the last `AppendLine`.
- `HasFans` is unrelated to the markdown; it is `Fans.Count > 0`.

### 11.3 `DiagnosticsRunner` (`--diagnostics`) wrapper

Writes UTF-8 **without BOM**. Content:

```
# TCC-G15 Modern 诊断报告
<blank>
- 时间:{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz}
- 版本:{assembly version ToString(3) ?? "0.0.0"}
- 程序:{Environment.ProcessPath}
- 管理员:{AdminCheck.IsAdministrator()}
- 模拟后端:{simulated}
- 通道错误:{channelError ?? "无"}
- 通道最后错误:{comChannel?.LastError ?? "无"}
- 旧版 QSettings:{reader.ResolvedPath | "未检测到"}
<blank>
{report.ToMarkdown()}
```

- Channel selection: `--simulate` / `--sim` (case-insensitive) ⇒ `SimulatedAwccChannel()`; otherwise
  `ComAwccChannel.TryOpen(out channelError)` else `new UnavailableAwccChannel(channelError)`.
- `ProbeOptions.IsAdministrator = AdminCheck.IsAdministrator()`.
- `InParameterNames` is supplied **only** when the channel is a real `ComAwccChannel`, and contains exactly three
  entries (insertion order): `Thermal_Information`, `GetFanSensors`, `Thermal_Control` →
  `GetInParameterNameForDiagnostics(...)` (value may be `null`).
- Report file name template: `diagnostics-{DateTime.Now:yyyyMMdd-HHmmss}.md`; `--diagnostics-out <path>`: if the
  full path ends (OrdinalIgnoreCase) in `.md` it is used verbatim (parent dir created), otherwise it is treated as
  a directory. Default location = app data directory.
- After writing: report path is copied to the clipboard (failure ignored) and printed to stdout; exit code `0`.
- Device stats are NOT re-printed by the runner (they are in the report; the comment explicitly avoids the
  "读取 0" contradiction).

### 11.4 Expected real-machine report (Dell G15, from `docs/13-真机探测结果.md`)

```
- 管理员权限:是
- WMI 通道:已打开
- 读取 / 写入 / 失败:101 / 0 / 0
往返延迟(中位):Thermal_Information(sensor 1) 12.4–14.5 ms,GetFanSensors(fan 50) 10.2–15.3 ms
| 50(0x32) | [1] | CPU | Sensor | 67–69 ℃ |
| 51(0x33) | [6] | GPU | Sensor | 0 ℃(独显断电) |
传感器扫描(1–48):仅 sensor 1(67–69 ℃)与 sensor 6(0 ℃)有读数,其余 46 个返回 0xFFFFFFFF
入参名:arg2;出参:argr;ReturnValue:Boolean
```

`0 ℃` is a **valid** reading (dGPU powered off); only `0xFFFFFFFF` / `0xFFFFFFFE` mean "no value".
Treating `0` as `null` would trip the fail-safe "sensor keeps failing" branch and force G-Mode.

---

## 12. Constants master table

| Constant | Value | Where |
|---|---|---|
| WMI namespace | `root\WMI` | `ComWbemSession.Namespace` |
| WMI class | `AWCCWmiMethodFunction` | `ComWbemSession.WmiClassName` |
| WMI query | `SELECT * FROM AWCCWmiMethodFunction` | `TryOpen` |
| COM ProgID | `WbemScripting.SWbemLocator` | `TryOpen` |
| Impersonation level | `3` (Impersonate) | `TryOpen` |
| method names | `Thermal_Information`, `GetFanSensors`, `Thermal_Control` | `ComAwccChannel` |
| in-param candidates | `arg2`, `arg`, `Arg0`, `Argument` | `FallbackInParamNames` |
| out-param candidates | `argr`, `arg1`, `ReturnValue` | `OutValueNames` |
| invalid return | `0xFFFFFFFF` | `AwccResult.Invalid` |
| unsupported return | `0xFFFFFFFE` | `AwccResult.Unsupported` |
| write success | `0` | `AwccResult.IsSuccess` |
| sensor ids | `1..48` | `AwccIds.SensorFirst/Last` |
| fan ids | `49..99` | `AwccIds.FanFirst/Last` |
| CPU / GPU sensor | `1` / `6` | `KnownCpuSensor` / `KnownGpuSensor` |
| max sensors per fan | `16` | `FanDiscovery.MaxSensorsPerFan` |
| fan hint table | `0x32→Cpu`, `0x33→Gpu` | `FanRoleHints.Default` |
| degrade / unavailable | `2` / `10` consecutive transport failures | `AwccDeviceOptions` |
| recovery probe interval | `30 s` | `AwccDeviceOptions` |
| plausible temperature | `-40..150 ℃` | `AwccDevice` and `NvmlGpu` |
| NVML sensor type | `0` (core) | `TemperatureSensorGpu` |
| NVML success | `0` | `NvmlSuccess` |
| NVML name buffer | `96` bytes UTF-8, NUL-trimmed | `ReadName` |
| NVML device index | `0` | `TryOpen` |
| simulated fans | `50→[1]`, `51→[6]` | `SimulatedAwccChannel` |
| simulated temps | sensor 1 ⇒ `55`, sensor 6 ⇒ `48` | `SimulatedAwccChannel` |
| simulated RPM | `1000 + duty*40` | `RpmProvider` default |
| probe latency iterations | `5` (median = sorted[n/2]) | `MeasureLatency` |
| topology cache limits | `1..8` entries accepted; `version = 1` | `FanTopologyCache.Matches`, `FanTopologyStore` |
| GPU fallback grace | `3` consecutive misses | `ThermalSession.GpuFallbackAfterMisses` |

---

## 13. Verbatim strings (Chinese must be preserved byte-for-byte)

| Context | Exact string |
|---|---|
| locator missing | `WbemScripting.SWbemLocator 未注册(系统组件缺失或 WMI 服务未启动)。` |
| no instance | `WMI 类 root\WMI:AWCCWmiMethodFunction 没有实例:驱动未安装、机型不支持,或当前不是管理员。` |
| connect failure | `连接 WMI 失败:{ex.Message}` |
| param-name read failure | `读取 {methodName} 入参名失败:{ex.Message}` |
| session not open | `session is not open` |
| out value unparseable | `{methodName}({candidate}) 出参无法解析(ReturnValue/argr)。` |
| invoke failure | `{methodName}({candidate}) 调用失败:{ex.Message}` |
| transport failure counter | `transport failure x{_consecutiveFailures}` |
| channel unopenable (arg validation) | `unknown AwccMethod` |
| id range violation | `id must be in range {first}..{last}.` |
| sensor index range | `sensor index must fit in 8 bits (0..255).` |
| unavailable channel default reason | `AWCC WMI 通道不可用` |
| probe, channel closed | `通道未打开。` |
| nvml.dll missing | `找不到 nvml.dll（未安装 NVIDIA 驱动或非 N 卡机型）。` |
| nvml init failed | `nvmlInit_v2 初始化失败。` |
| nvml no handle | `NVML 取不到第 0 号显卡句柄。` |
| nvml load failed | `加载 NVML 失败:{ex.Message}` |
| report title (probe) | `## TCC-G15 硬件自检报告` |
| report title (diagnostics) | `# TCC-G15 Modern 诊断报告` |
| admin line | `- 管理员权限:{是 \| **否**(硬件访问会被拒绝)}` |
| channel line | `- WMI 通道:{已打开 \| **打开失败**}` |
| no fans hint | `> 没有发现任何风扇。请确认是否以管理员身份运行,以及机型是否支持。` |
| param not found cell | `未发现(将尝试 arg2/arg/Arg0)` |
| empty table cell | `未采集` |
| USTT line values | `未探测(只读模式不会写)` / `可用` / `不可用,退回 151` |
| runtime log (host) | `已打开真实 WMI 通道 root\WMI:AWCCWmiMethodFunction。` / `无法打开 AWCC WMI 通道:` / `没有发现风扇(驱动缺失或非 Dell 机器)。` / `风扇拓扑缓存命中({n} 个):{path}` / `风扇扫描完成,已缓存 {n} 个风扇:{path}` / `GPU 温度源:NVML({name ?? 未知型号})` / `GPU 温度源:AWCC({nvmlError})` / `使用模拟硬件通道(--simulate):温度按正弦波生成。` |
| simulated session errors | `session closed` / `method '{methodName}' not simulated` / `simulated transport failure` |
| FanDescriptor names | `CPU`, `GPU`, `Fan {Index+1}` |
| thermal display names | `Custom`, `Balanced`, `G Mode`, `G_Mode` |

---

## 14. Subtle behaviours a port must preserve (checklist)

1. **`argr`, not `ReturnValue`.** Data lives in the out-parameter; `ReturnValue` is a boolean and is always skipped.
   Out-value lookup order `argr → arg1 → ReturnValue`, then a full enumeration skipping booleans.
2. **Two-argument `ExecMethod_`** on the query-result instance; `service.Get(path)` must never be used.
3. **In-param discovery**: index enumeration of `InParameters.Properties_` first, then candidate probes
   `arg2/arg/Arg0/Argument`; the discovered name (including `null`) is cached per method for the session.
4. **Candidate invoke loop**: discovered name first, then fallbacks deduped (`Ordinal`).
   Exception ⇒ next candidate; **unparseable out value ⇒ immediate failure** (no fallback).
5. **`LastError` lifetime**: `null` only after a successful invoke; otherwise last error text; it is not reset by
   anything else (and `AwccDevice.LastError` likewise persists across recovery).
6. **`raw = 0xFFFFFFFF` on every failure path** (closed session, all candidates failed, unparseable out value).
7. **Unsupported set**: `0xFFFFFFFF` **and** `0xFFFFFFFE` both ⇒ `null`; `0` ⇒ valid zero for reads, success for writes.
8. **`unchecked((int)raw)`** conversions; temperature filter `-40..150`; RPM has no filter.
9. **Failures are transport-only**; unsupported/invalid values do not degrade health.
10. **Health thresholds** 2 / 10, recovery interval 30 s, `_lastProbeAt` also stamped on write suppression and on
    the transition to `Unavailable`; suppressed calls are not counted and not sent.
11. **Initial `_lastProbeAt = TimeSpan.MinValue`**: `now - MinValue` would overflow `TimeSpan` for any positive
    `now`; unreachable because health only becomes `Unavailable` together with `_lastProbeAt = now`.
    (A Rust port should model this as `Option<Instant>`/`Option<Duration>`, not reproduce the sentinel.)
12. **Balanced**: probe 160 once; success = the mode is already applied (no second write); failure sets
    `UsttBalancedWorks = false` permanently and writes 151 within the same call.
13. **RPM%-memo**: only memoised when `Health == Ok`; returns `null` without any channel call once memoised.
14. **Fan scan**: `49..99`, `count > 0`, cap 16, keep sensor ids `> 0` (no upper bound), `Index` = accepted order.
15. **Role resolution**: primary sensor first, then whole-list majority; hint only when evidence absent;
    conflict ⇒ `Unknown` + source `Conflict` (never guess).
16. **Topology cache**: `Matches` requires exact order equality and `1..8` entries; `Restore` re-resolves roles;
    file is camelCase indented JSON with `version: 1` (unvalidated); all IO errors are silent.
17. **Probe is read-only** and partial results survive an exception; latency measurement runs even when the
    channel is closed and does not touch `AwccDevice` stats.
18. **COM lifetime**: `Marshal.FinalReleaseComObject(instance)` exactly once, guarded and swallowed.
19. **NVML**: candidate path order, cdecl delegates, index 0, sensor type 0, `96`-byte UTF-8 name read once,
    `-40..150` filter, all failures ⇒ `null`, library handle leaked, `shutdown` not called when `init` fails,
    `shutdown` called when the handle lookup fails and on the exception path.
20. **Simulator fidelity**: `Invocations` counts transport failures; `Thermal_Control` other-selectors return `1`;
    RPM% returns `0` for unknown fans (not invalid); `TemperatureFromSpeed` result is discarded;
    `ApplyMode` casts to `byte` with no validation; `IsOpen` always true.

Out of scope for this document (handled by the sampling/fail-safe layers): write throttling
(`FanSpeedWriter`, min interval/deadband), fail-safe state machine thresholds, mode-controller restore logic,
settings schema, UI text.
