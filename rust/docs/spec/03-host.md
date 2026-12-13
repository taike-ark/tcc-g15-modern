# 03 — 宿主层(Host)行为规格

> 目标:把 `TccG15.AppHost` + 其直接依赖的 `TccG15.App`(采样/生命周期/自启/日志/热键服务)与宿主相关 `TccG15.Core` 语义,抽取成可 1:1 复刻的行为规格。
> 本文只描述**现状行为**,不提出新设计。所有中文文案、格式串、数字阈值均照抄源码。
> `[MUST]` = 复刻必须一致的可观察行为;`[NOTE]` = 实现约束/易错点。

来源(权威文件):

| 主题 | 文件 |
|---|---|
| 进程入口/CLI/提权 | `src/TccG15.AppHost/Program.cs`、`CliOptions.cs`、`Elevation.cs`、`app.manifest` |
| 数据目录 | `src/TccG15.AppHost/AppPaths.cs` |
| WPF 应用壳 | `src/TccG15.AppHost/HostApp.cs` |
| 组合根 | `src/TccG15.AppHost/HostRuntime.cs` + `.Window.cs` / `.Tray.cs` / `.Diagnostics.cs` |
| 托盘 | `src/TccG15.AppHost/Tray/TrayService.cs`、`TrayIconRenderer.cs`、`TrayFlyoutController.cs` |
| 热键 | `src/TccG15.AppHost/Hotkeys/WindowHotkeyBackend.cs`、`src/TccG15.App/Hotkeys/HotkeyService.cs` |
| 采样 | `src/TccG15.App/Sampling/SamplingLoop.cs`、`Watchdog.cs` |
| 生命周期 | `src/TccG15.App/Lifecycle/SingleInstance.cs`、`SessionMarker.cs` |
| 自启 | `src/TccG15.App/Startup/AutostartTask.cs`、`LegacyTaskProbe.cs` |
| 日志 | `src/TccG15.App/Diagnostics/RollingLog.cs` |
| 诊断 CLI | `src/TccG15.AppHost/DiagnosticsRunner.cs`(下钻 `TccG15.Hardware/HardwareProbe.cs`) |

进程形态:`WinExe`,目标 `net8.0-windows`,程序集名 `TccG15`(可执行文件 `TccG15.exe`),WPF + WinForms 同时启用,`ApplicationHighDpiMode=PerMonitorV2`,`InvariantGlobalization=false`。

---

## 1. 进程入口与启动编排

### 1.1 `Main` 顶层兜底 [MUST]

```
[STAThread] int Main(string[] args)
```

1. `try { return Run(args); }`
2. `catch (Exception ex)`:
   - `WriteFatalLog(ex)`;
   - `MessageBox.Show("TCC-G15 启动失败:" + ex.Message + "\n\n详细信息:%TEMP%\\tccg15-fatal.log", "TCC-G15", OK, Error)` —— 注意文案里的 `%TEMP%` 是**字面量**,不做展开;
   - `return 1`。

`WriteFatalLog`(自身异常全部吞掉,连日志都写不了时只剩 MessageBox):

- 路径:`Path.Combine(Path.GetTempPath(), "tccg15-fatal.log")`。
- 追加写(`File.AppendAllText`),编码 `UTF8Encoding(false)`(无 BOM)。内容逐行:
  1. `# {DateTimeOffset.Now:O} 启动失败`
  2. `进程:{Environment.ProcessPath}`
  3. `命令行:{string.Join(' ', Environment.GetCommandLineArgs())}`
  4. `数据目录:{AppPaths.DataDirectory}` ← 会触发数据目录惰性解析
  5. `APPDATA:{Environment.GetFolderPath(ApplicationData)}`
  6. 空行
  7. `exception.ToString()`

### 1.2 `Run` 的执行顺序(严格按此顺序,先命中先返回)[MUST]

| # | 条件 | 动作 | 退出码 |
|---|---|---|---|
| 1 | — | `var options = CliOptions.Parse(args)` | — |
| 2 | `options.ShowHelp` | `MessageBox.Show(CliOptions.Usage, "TCC-G15", OK, Information)` | `0` |
| 3 | `options.Error is string error` | `MessageBox.Show(error + "\n\n" + CliOptions.Usage, "TCC-G15", OK, Warning)` | `2` |
| 4 | `options.Diagnostics` | `return DiagnosticsRunner.Run(args, options.DiagnosticsOutput)`(把**原始 args** 传下去) | `0`(内部异常则冒泡到 `Main` → 1) |
| 5 | `options.ExportSettingsPath is string exportPath` | `return DiagnosticsRunner.ExportSettings(exportPath)` | `0` 成功 / `1` 失败 |
| 6 | `ShouldSelfElevate(options) && Elevation.TryRelaunch(args, out _)` | 已拉起提权实例,**本进程立即退出** | `0` |
| 7 | 其它 | `new HostApp(options).Run()` | `Application.Run()` 的退出码(`Shutdown(1)` ⇒ 1,正常 ⇒ 0) |

语义要点:

- `--help` / `--diagnostics` / `--export-settings` 全部**先于**提权判断,因此不会被 UAC 打扰。
- `--import-settings` **不在** `Run` 里处理;它在 `HostRuntime.LoadSettings()` 内生效(仍要走完整启动流程;它不抑制自动提权,提权时该参数被原样转发)。
- `--diagnostics-out <path>` 只在同时给出 `--diagnostics` 时才有意义;单独出现**不报错、无效果**(不会触发诊断、不写文件)。
- 第 6 步成功即表示「子进程已接管」,父进程拿 `0` 退出,不做任何清理(此时还没有互斥体、没有日志、没有窗口)。

### 1.3 `CliOptions` 完整解析表 [MUST]

解析循环:`for (i = 0; i < args.Length; i++)`,用 `arg.ToLowerInvariant()` 进 `switch`(即**大小写不敏感**,`--MINIMIZED` 合法);错误槽位用 `error ??= ...`(只保留**第一个**错误,后续错误被丢弃),**任何**错误都不会中断解析。

| 规范形式 | 同时接受的别名 | 形态 | 效果 |
|---|---|---|---|
| `--minimized` | `-m` | 开关 | `Minimized = true` |
| `--autostart` | — | 开关 | `Autostart = true`(仅日志/诊断区分) |
| `--no-elevate` | — | 开关 | `NoElevate = true`(禁止自动提权) |
| `--elevated` | — | 开关 | `Elevated = true`(内部标记,抑制再次提权;提权时由 `Elevation` 追加) |
| `--rescan-fans` | — | 开关 | `RescanFans = true`(忽略 `fans.json`) |
| `--perf` | — | 开关 | `Perf = true` |
| `--simulate` | `--sim`、`-s` | 开关 | `Simulate = true` |
| `--safe-mode` | — | 开关 | `SafeMode = true` |
| `--diagnostics` | — | 开关 | `Diagnostics = true` |
| `--diagnostics-out <path>` | — | 取值(吃掉下一个 argv) | `DiagnosticsOutput = <path>` |
| `--export-settings <path>` | — | 取值 | `ExportSettingsPath = <path>` |
| `--import-settings <path>` | — | 取值 | `ImportSettingsPath = <path>` |
| `--help` | `-h`、`/?` | 开关 | `ShowHelp = true` |
| 其它 | — | — | `error ??= $"未知参数:{arg}"`(**回显原始大小写**),继续解析 |

取值型选项的细节:

- 若 `i + 1 >= args.Length`:
  - `--diagnostics-out` → `error ??= "--diagnostics-out 需要一个路径参数。"`
  - `--export-settings` → `error ??= "--export-settings 需要一个路径参数。"`
  - `--import-settings` → `error ??= "--import-settings 需要一个路径参数。"`
  - `break`(只跳出 `switch`,循环继续,下一个 arg 不被消费)
- 否则 `value = args[++i]`:**不做任何校验**、不展开环境变量、不判存在性;**重复出现时后者覆盖前者**。
- [NOTE] 由于不校验,`--diagnostics-out --perf` 会把字面量 `--perf` 当作路径并消费掉,`--perf` 不生效。
- 没有 `/h`、没有 `-help`、没有 `--safe` 之类前缀缩写;`/` 开头的只有 `/?` 一个。

### 1.4 `--help` 文本(`CliOptions.Usage`,逐字)[MUST]

C# raw string:无尾随换行;每行前置两个空格。

```
用法:TccG15.exe [选项]

  --minimized              启动后直接驻留托盘(旧版兼容)
  --autostart              由开机自启任务拉起(权限日志用)
  --no-elevate             不自动请求管理员权限(只读运行)
  --rescan-fans            忽略风扇拓扑缓存,重新扫描
  --perf                  每 10 秒在日志输出一次性能计数
  --elevated               内部标记:已经提权,避免重复弹 UAC
  --simulate               使用模拟硬件通道(无 Dell 机器也能演示/开发 UI)
  --safe-mode              安全模式:只读,不切换模式、不写风扇
  --diagnostics            输出诊断报告(Markdown)到日志目录后退出
  --diagnostics-out <path> 指定诊断报告输出文件/目录(便于提权运行后取回)
  --export-settings <path> 导出当前配置后退出
  --import-settings <path> 导入配置后启动
  --help                   显示本帮助
```

[NOTE] `--perf` 行的对齐比其它行少一个空格(源码如此),复刻时保留,否则快照测试会挂。

### 1.5 自动提权判定 `ShouldSelfElevate` [MUST]

同时满足全部 7 条才尝试 `runas` 重启自身:

1. `!options.Elevated`
2. `!options.NoElevate`
3. `!options.Simulate`
4. `!options.SafeMode`
5. `!options.Diagnostics`
6. `options.ExportSettingsPath is null`
7. `!AdminCheck.IsAdministrator()`

`AdminCheck.IsAdministrator()` = `shell32!IsUserAnAdmin()`;`DllNotFoundException` / `EntryPointNotFoundException` 时返回 `false`。

### 1.6 `HostApp : Application`(WPF 壳,保持极薄)[MUST]

构造:`ShutdownMode = ShutdownMode.OnExplicitShutdown`(窗口全关也不自动退出)。

`OnStartup`:

1. `base.OnStartup(e)`。
2. 挂三个兜底:`DispatcherUnhandledException`、`AppDomain.CurrentDomain.UnhandledException`、`SessionEnding`。
3. `_runtime = new HostRuntime(_cli, Dispatcher)`。
4. `try { _runtime.Start(this); }`
   `catch (Exception ex) when (ex is not OutOfMemoryException)` → `MessageBox.Show("启动失败:" + ex.Message + "\n\n详细日志:" + Path.Combine(AppPaths.LogDirectory, "app.log"), "TCC-G15", OK, Error)`;`Shutdown(1)`。

`OnExit`:`_runtime?.Dispose()`(幂等,内部走 `Shutdown()`),再 `base.OnExit(e)`。

`OnDispatcherUnhandledException`(UI 线程异常):

- `_uiErrorCount++`;`_runtime?.LogError($"界面异常 #{_uiErrorCount}:" + e.Exception)`;`e.Handled = true`(**吞掉**,进程不死)。
- 仅当 `_uiErrorCount == 1` 弹一次:`MessageBox.Show("界面出现异常,程序会继续运行。后续同类异常只写入日志。\n\n" + e.Exception.Message, "TCC-G15", OK, Warning)`。

`OnDomainUnhandledException`(进程将死)/ `OnSessionEnding`(注销/关机):`try { _runtime?.Dispose(); } catch { }` —— 尽量把模式恢复回 Balanced,异常全吞。

### 1.7 `HostRuntime.Start(application)` 精确顺序 [MUST]

`HostRuntime` 构造(`new HostRuntime(cli, dispatcher)`)已完成:

- `_dataDirectory = AppPaths.DataDirectory`(首次解析);
- `_fanCachePath = <data>\fans.json`;
- `Directory.CreateDirectory(_dataDirectory)`;
- `_log = new RollingLog(<data>\logs\app.log)`;
- `_store = new JsonSettingsStore(<data>\settings.json)`;
- `_marker = new SessionMarker(<data>\session.marker)`;
- `_settings = new AppSettings()`(默认值,尚未读盘)。

`Start`:

1. `_application = application`;`_safeMode = cli.SafeMode`;`_administrator = AdminCheck.IsAdministrator()`;`_usingSimulator = cli.Simulate`。
2. 日志:`=== TCC-G15 Modern 启动 (pid {Environment.ProcessId}, admin={_administrator}, autostart={cli.Autostart}, elevated={cli.Elevated}, simulate={_usingSimulator}, safe-mode={_safeMode}) ===`
3. 日志:`程序路径:{Environment.ProcessPath}`
4. 日志:`数据目录:{_dataDirectory}`;若 `AppPaths.UsedFallback` 追加 `(首选目录不可写,已回退)`(紧贴其后,无空格)。
5. `LoadSettings()`(详见 §1.8)。
6. 日志:`[启动打点] 配置 {_uptime.ElapsedMilliseconds} ms`(`_uptime` 在构造时 `Stopwatch.StartNew()`)。
7. `AcquireSingleInstance()`(§3)。
8. `CreateDevice()`(§1.9);随后日志 `[启动打点] 硬件 {ms} ms`。
9. `CreateSession()`(§5.4)。
10. `RestoreDirtyState()`(§5.8)。
11. `_viewModel = new ShellViewModel(this)`(构造内含 5 个页面 VM 与 `SettingsViewModel`,`SettingsViewModel` 构造里会读 `host.Settings`)。
12. 采集身份/型号:
    - `cpuName = ReadCpuName()`(§5.9);
    - `gpuName = ShortGpuName(_gpuTemperature?.Name)`;
    - `_viewModel.SetGpuName(gpuName)`、`SetCpuName(cpuName)`;
    - `_viewModel.SetFanSensors(cpuFan?.SensorIds.Count, gpuFan?.SensorIds.Count)`(角色为 Cpu/Gpu 的第一个风扇,找不到则 `null`);
    - `(deviceName, biosVersion) = ReadSystemIdentity()`;`_viewModel.SetDeviceInfo(deviceName, biosVersion)`;
    - 日志:`设备:{deviceName ?? "未知"} / BIOS {biosVersion ?? "未知"} / CPU {cpuName ?? "未知"} / GPU {gpuName ?? "未知(仅 AWCC)"}`。
13. `_viewModel.PropertyChanged += OnViewModelPropertyChanged`。
14. `_shell = CreateShell(_viewModel)`(§5.5);日志 `[启动打点] 窗口 {ms} ms`。
15. `CreateTray()`(§6);日志 `[启动打点] 托盘 {ms} ms`。
16. `ApplyRuntimeSettings(_settings, restartSampling: false)`(§5.4)—— 热键在此首次注册。
17. 若 `_settings.HotKeyEnabled && _hotkey is null` → `Notify("快捷键不可用", _lastHotkeyError ?? "注册失败", warning: true)`。
18. `StartSampling()`;日志:`采样线程已启动,周期 {SamplePeriodMs} ms。`
19. 若 `!_cli.Minimized` → `_shell.Show(); _shell.Activate();`。
20. 日志:`启动完成:{ms} ms(风扇 {_fans.Count} 个,采样 {_settings.SamplePeriodMs} ms)`
21. 若 `_settings.MigrationSource is not null` → `Notify("已迁移旧版设置", "配置来自旧版 TCC-G15;原注册表键保持不动,随时可以退回去。")`。
22. 若 `!_administrator && !_usingSimulator` → `Notify("未以管理员身份运行", "温度可能读不到、模式切换会被驱动拒绝。可在「设置」里一键提权重启。")`。
23. `WarnAboutLegacyAutostart()`(§8.4)。

[NOTE] 步骤 5(读配置)**先于**步骤 7(单实例判定):第二个实例会先读配置、写日志,然后才退。

### 1.8 `LoadSettings` [MUST]

1. `loaded = _store.Load()`;对 `_store.LastLoadIssues` 每条 `_log.Warn($"配置:{issue.Field} - {issue.Message}")`。
2. 旧版迁移(仅当 `loaded.MigrationSource is null`):
   - `var legacy = new LegacyQSettingsReader()`;若 `legacy.HasLegacyData`:
     - `MigrationResult migrated = SettingsMigrator.FromLegacy(legacy)`;
     - `migrated.MigratedAnything` → `loaded = migrated.Settings with { MigrationSource = loaded.MigrationSource ?? "qsettings-1.6.x" }`;日志 `已从旧版 QSettings 迁移 {migrated.MigratedFields} 个字段。`;`TrySave(loaded)`;
     - 否则日志:`检测到旧版 QSettings({legacy.ResolvedPath}),但没有可迁移的字段。`
3. `--import-settings`:`JsonSettingsStore.TryLoadFrom(path, out importError)`;
   - 成功 → `loaded = imported`;`TrySave(loaded)`;日志 `已导入配置:{importPath}`;
   - 失败 → `_log.Warn("导入配置失败:" + importError)`。
4. `_settings = ClampWindowToScreen(loaded)`。

`ClampWindowToScreen(settings)`:

- 若 `WindowX` 或 `WindowY` 为 `null` → 原样返回。
- `width = WindowWidth ?? 1080`;`height = WindowHeight ?? 680`。
- 取 `SystemParameters.VirtualScreenLeft/Top/Width/Height` 组成虚拟桌面矩形。
- 相交判定:`x < right && (x + width) > left && y < bottom && (y + height) > top`。
- 相交 → 原样返回。
- 不相交 → `_log.Warn($"窗口位置 ({x},{y}) 不在任何屏幕内,已改为居中。")`,并 `with { WindowX = null, WindowY = null }`(尺寸保留)。

### 1.9 `CreateDevice` [MUST]

1. 通道选择:
   - `_cli.Simulate` → `new SimulatedAwccChannel()`,并设 `simulated.TemperatureProvider = SimulatedTemperature`;日志 `使用模拟硬件通道(--simulate):温度按正弦波生成。`
   - 否则 `ComAwccChannel.TryOpen(out error)`:
     - 成功 → 用它;日志 `已打开真实 WMI 通道 root\WMI:AWCCWmiMethodFunction。`
     - 失败 → `new UnavailableAwccChannel(error)`;`_log.Error("无法打开 AWCC WMI 通道:" + error)`。
2. `_device = new AwccDevice(channel, _clock)`(`_clock = new StopwatchClock()`)。
3. `_gpuTemperature = NvmlGpu.TryOpen(out nvmlError)`;日志二选一:
   - 失败:`GPU 温度源:AWCC({nvmlError})`
   - 成功:`GPU 温度源:NVML({_gpuTemperature.Name ?? "未知型号"})`
4. `_fans = LoadOrDiscoverFans()`;日志二选一:
   - 空:`没有发现风扇(驱动缺失或非 Dell 机器)。`
   - 非空:`发现 fan{id}={Role}({RoleSource}), fan{id}=...`(`string.Join(", ", ...)`,`Role`/`RoleSource` 用枚举名)。

`LoadOrDiscoverFans()`:

- `cached = _cli.RescanFans ? null : FanTopologyStore.TryLoad(_fanCachePath)`;
- 若 `cached is { Count: > 0 } && FanTopologyCache.Matches(_device, cached)`:
  - 日志 `风扇拓扑缓存命中({cached.Count} 个):{_fanCachePath}`;
  - 返回 `FanTopologyCache.Restore(cached)`(角色重新按传感器/机型提示表解析)。
- 否则 `FanDiscovery.Discover(_device)`;若非空 → `FanTopologyStore.Save(_fanCachePath, FanTopologyCache.Capture(discovered))` + 日志 `风扇扫描完成,已缓存 {n} 个风扇:{_fanCachePath}`;返回扫描结果。

`SimulatedTemperature(sensorId)`:`phase = _clock.Now.TotalSeconds / 90.0`;`1 => round(62 + 11·sin(phase))`;`6 => round(55 + 9·sin(phase + 0.8))`;其它 `null`。

### 1.10 各 flag 生效点汇总 [MUST]

| flag | 生效点 |
|---|---|
| `--minimized` | `Start` 步骤 19 跳过 `Show/Activate`(窗口存在但隐藏,仍可托盘/热键唤起) |
| `--autostart` | 仅启动横幅 `autostart=`;无行为差异 |
| `--elevated` | 抑制自动提权;仅横幅 `elevated=` |
| `--no-elevate` | 抑制自动提权 |
| `--rescan-fans` | `LoadOrDiscoverFans` 跳过缓存读取 |
| `--perf` | `UpdateUi` 末尾 `LogPerf`(§10.3) |
| `--simulate` | 模拟通道 + 正弦温度;抑制自动提权;抑制「未以管理员身份运行」提示;托盘 tooltip 追加 `[模拟后端]`;诊断页标注「模拟后端」 |
| `--safe-mode` | 抑制自动提权;`RestoreDirtyState`/`TryApplyMode`/`Shutdown` 全部跳过硬件写;`ApplyCustomCurve` 直接返回错误;诊断页/日志标注 |
| `--diagnostics` | 无界面跑诊断后退出(§9) |
| `--diagnostics-out` | 仅配合 `--diagnostics` |
| `--export-settings` | 无界面导出后退出(§9.4) |
| `--import-settings` | `LoadSettings` 步骤 3(启动后覆盖配置并落盘) |
| `--help` | 弹 Usage,退出 0 |

### 1.11 `app.manifest` 要点

- `assemblyIdentity version="2.0.0.0" name="TccG15.app"`;`supportedOS` = Windows 10/11 GUID `{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}`。
- `longPathAware=true`(SMI/2016/WindowsSettings)。
- **不强制提权**:`requestedExecutionLevel level="asInvoker" uiAccess="false"`(提权只由进程内 `runas` 完成)。
- 高 DPI 由 csproj `ApplicationHighDpiMode=PerMonitorV2` 提供(manifest 注释说明)。

---

## 2. 数据目录、文件与日志

### 2.1 `AppPaths` 解析 [MUST]

- 环境变量名:`TCCG15_DATA_DIR`。
- 惰性单例:`Lazy<string>(Resolve, isThreadSafe: true)`,`DataDirectory` 首次访问时求值。
- 候选顺序:
  1. `Path.GetFullPath(env.TCCG15_DATA_DIR)`(仅当非 `null`/非空白);本步的 `GetFullPath` 异常**不捕获**(会走 `Main` 的致命路径);
  2. `<APPDATA>\TccG15Modern`;
  3. `<LOCALAPPDATA>\TccG15Modern`;
  4. `<TEMP>\TccG15Modern`。
- 逐级写探测 `IsWritable(dir)`:
  - `Directory.CreateDirectory(dir)`;
  - 写 `<dir>\.write-probe`,内容 `ok`,`UTF8Encoding(false)`;
  - `File.Delete(probe)`;
  - `catch (IOException | UnauthorizedAccessException | NotSupportedException) → false`。
- 第一个可写候选即返回;`UsedFallback = (index > 0)`(相对上面的**候选列表下标**)。
- 全部不可写:返回 `candidates[0]`,`UsedFallback = false`(后续写失败由各处 catch 兜住,保证程序能起来)。
- 派生路径:`LogDirectory = <data>\logs`;`SettingsPath = <data>\settings.json`;`SessionMarkerPath = <data>\session.marker`;风扇缓存 `<data>\fans.json`(在 `HostRuntime` 内拼)。

[NOTE] `UsedFallback` 只在解析时设置一次;`TCCG15_DATA_DIR` 指向不可写目录时,`UsedFallback` 为 `true`(因为 APPDATA 在下标 1)。

### 2.2 `settings.json` [MUST]

序列化选项(`System.Text.Json`):

- `WriteIndented = true`;`PropertyNamingPolicy = CamelCase`;`DefaultIgnoreCondition = Never`(**null 值也写出**);
- `Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping`(中文原样,不转 `\uXXXX`);
- 转换器顺序:`ThemePreferenceConverter`,`ThermalModeJsonConverter`,`JsonStringEnumConverter`。

写入(`Save` / `SaveTo`):

1. `Directory.CreateDirectory(<dir>)`;
2. 临时文件 `<path>.tmp`,`FileMode.Create`、`FileShare.None`;
3. `StreamWriter.Write(json)` + `Flush()`,`stream.Flush(flushToDisk: true)`;
4. `File.Move(temp, path, overwrite: true)`(原子替换;宕机不留半截 JSON)。

读取(`Load`):

- 文件存在 → `File.ReadAllText` + 反序列化;否则 issue `("file", "配置文件不存在,使用默认值:{path}")`;
- `IOException|UnauthorizedAccessException|JsonException` → issue `("file", "读取配置失败,使用默认值:{msg}")`;
- 一律再走 `SettingsNormalizer.Normalize(raw)`(其 issues 追加);结果写入 `LastLoadIssues`;返回归一化后的配置(**永不抛异常**)。

字段(声明顺序即 JSON 键顺序,默认值见括号;全部为 camelCase):

`schemaVersion`(1)、`mode`("Balanced";枚举写字符串,如 `Balanced`/`GMode`/`Custom`,读时未知值回退 `Balanced`,也接受数字)、`cpuFanSpeed`(60)、`gpuFanSpeed`(60)、`failSafeEnabled`(true)、`cpuThresholdC`(95)、`gpuThresholdC`(85)、`triggerDelaySeconds`(8)、`resetDelaySeconds`(60)、`tripOnSensorFailure`(true)、`notifyOnFailSafe`(true)、`minimizeOnClose`(null → 「还没问过用户」)、`windowX`/`windowY`/`windowWidth`/`windowHeight`(null)、`theme`("System";`System|Light|Dark`,读时未知回退 `System`)、`samplePeriodMs`(1000)、`historyEnabled`(true)、`hotKeyVk`(128 = 0x80)、`hotKeyModifiers`(0)、`hotKeyEnabled`(true)、`glassEnabled`(false)、`motionEnabled`(true)、`curveEnabled`(false)、`cpuCurve`(`[]`)、`gpuCurve`(`[]`)、`curvePreset`("均衡")、`migrationSource`(null)、`legacyTaskNoticed`(false)。

曲线节点元素:`{"tempC":<int>,"speed":<int>}`。

归一化夹取(`SettingsNormalizer`,日志前缀 `配置被修正:`/`配置:`):

| 字段 | 规则/issue 文案 |
|---|---|
| 整份为 null | `AppSettings` `配置为空,已使用默认值。` |
| `SchemaVersion` | `<=0` 或 `>1` → `未知 schema {v},按当前版本处理。` → 置 1 |
| `Mode` | 非三选一 → `模式 {mode} 不是用户可选值,回退 Balanced。` |
| `CpuFanSpeed`/`GpuFanSpeed` | 夹到 0..255;`转速 {v} 越界,夹取为 {c}。` |
| `CpuThresholdC` | 50..100;`阈值 {v} ℃ 越界,夹取为 {c} ℃。` |
| `GpuThresholdC` | 50..95;同上文案 |
| `SamplePeriodMs` | 500..5000;`采样周期 {v} ms 越界,已夹取。` |
| `HotKeyVk` | 0x01..0xFE;`热键 0x{V:X2} 非法,回退 F17(0x80)。` |
| `HotKeyModifiers` | 0..15;`修饰键掩码 {v} 越界,已清零。` |
| `TriggerDelaySeconds` | 3..30;`触发时长 {v} s 越界,已夹取。` |
| `ResetDelaySeconds` | 10..300;`复位延迟 {v} s 越界,已夹取。` |
| `WindowWidth` | 640..7680 之外 → null;`窗口宽度 {v} 不合理,改为居中默认。` |
| `WindowHeight` | 480..4320 之外 → null;`窗口高度 {v} 不合理,改为居中默认。` |
| `WindowX`/`WindowY` | -20000..20000 之外 → null;`窗口 X={v} 越界,改为居中。` / `窗口 Y={v} 越界,改为居中。` |
| `CurvePreset` | 必须 ∈ {静音, 均衡, 性能};`未知曲线预设 '{v}',回退 均衡。` |
| `CpuCurve`/`GpuCurve` | 节点温度夹到 20..105、速度 0..255(`曲线节点 ({t}℃, {s}) 越界,已夹取为 ({t2}℃, {s2})。`);按温度升序排序;同温度保留后者;去重后 < 2 点 → 清空(`曲线少于 2 个节点,已回退预设曲线。`) |

### 2.3 `session.marker` [MUST]

- 路径:`<data>\session.marker`。
- `Begin(mode)`:先 `CreateDirectory(目录)`,写 `<path>.tmp`,内容恰好两行:
  ```
  mode={ThermalModes.ToLegacyName(mode)}
  started={DateTimeOffset.Now:O}
  ```
  (`GMode` → `G_Mode`),然后 `File.Move(tmp, path, overwrite: true)`。`IOException|UnauthorizedAccessException` 全吞(标记写不了只失去脏状态检测能力)。
- `TryReadDirty(out mode)`:
  - 文件不存在 → `false`;
  - 逐行找首行 `mode=` 前缀(`StringComparison.Ordinal`),取值 `line[5..].Trim()`,`ThermalModes.TryParseLegacy` 解析(`Balanced` / `G_Mode` / `GMode` / `G Mode` / `Custom`,大小写敏感),失败 → `Balanced`;返回 `true`;
  - 文件存在但无 `mode=` 行 → 仍返回 `true`(保守按未正常退出处理),`mode = Balanced`;
  - `IOException|UnauthorizedAccessException` → `false`。
- `Clear()`:`File.Exists` 则删除,异常吞掉。

### 2.4 `fans.json`(风扇拓扑缓存)[MUST]

```json
{
  "version": 1,
  "fans": [
    { "fanId": 50, "sensors": [1] }
  ]
}
```

- 选项:`CamelCase` + `WriteIndented = true`(无自定义 encoder)。
- 读:`Document.Version` 忽略;`Fans == null || Count == 0` → `null`;逐项丢弃 `fanId <= 0` 或 `sensors == null`;结果空 → `null`;`IOException|UnauthorizedAccessException|JsonException|NotSupportedException` → `null`。
- 写:失败全吞(缓存写不了不影响启动)。
- 校验 `FanTopologyCache.Matches(device, entries)`:
  - `entries.Count` 必须 1..8,否则不匹配;
  - 每个 entry:`ReadFanSensorCount(fanId)` 为 `null` 或 `<= 0` → 不匹配;
  - 取 `min(count, FanDiscovery.MaxSensorsPerFan)` 个传感器,保留 `> 0` 的值,必须与缓存的 `SensorIds.Where(id => id > 0)` **顺序完全一致**,否则不匹配。
- `Restore`:`fanId <= 0` 丢弃,传感器只保留 `> 0`;`Index` 按顺序重排;`Role = Unknown`/`RoleSource = None` 后交 `FanRoleResolver.Resolve` 重新判角色。

### 2.5 `app.log` 与轮转 [MUST]

- 路径:`<data>\logs\app.log`(目录按需创建)。
- 构造:`RollingLog(path, maxBytes = 2*1024*1024, keepFiles = 2)`;`maxBytes` 下限夹到 64 KiB;`keepFiles` 夹到 1..9;`MinimumLevel = Info`(Debug 被丢弃)。
- 句柄:`FileStream(path, Append, Write, FileShare.Read)` + `new StreamWriter(stream, Encoding.UTF8)`(新建文件带 UTF-8 BOM),`AutoFlush = false`,但**每行显式 `Flush()`**。
- 行格式(InvariantCulture,`WriteLine`):

  ```
  {DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss.fff} [{LEVEL}] {message}
  ```

  `LEVEL` = `DEBUG|INFO|WARN|ERROR`(`level.ToString().ToUpperInvariant()`)。
- 轮转:每写完一行,若 `writer.BaseStream.Length >= maxBytes` 立即轮转(先 `Dispose` writer 并置空,再搬文件,下次写入重新以 Append 打开)。
- 轮转顺序:for `index = keepFiles .. 1`:`source = (index == 1) ? app.log : RotatedPath(index-1)`;`target = RotatedPath(index)`;存在则 `File.Move(source, target, overwrite: true)`;`IOException` 吞掉。`RotatedPath(i) = {stem}.{i}{ext}`(`app.1.log`、`app.2.log`)。于是 `keepFiles=2` 时最多 3 个文件(`app.log`、`app.1.log`、`app.2.log`),5 次以上轮转后最旧者被覆盖。
- 任何 `IOException|UnauthorizedAccessException` 全吞,**日志失败绝不能让应用崩溃**。
- `Dispose`:置 `_disposed`、释放 writer;之后所有写入变成 no-op。

### 2.6 其它文件

| 文件 | 位置 | 说明 |
|---|---|---|
| `<path>.tmp` | 与 `settings.json` 同目录 | 原子写中间产物(正常应被 `Move` 掉) |
| `session.marker.tmp` | 数据目录 | 同上 |
| `tcc-g15-task-<pid>.xml` | `%TEMP%` | 自启任务 XML,`Encoding.Unicode`(UTF-16LE+BOM);`TryCreate` 的 `finally` 里删除(`IOException` 吞) |
| `diagnostics-<yyyyMMdd-HHmmss>.md` | 数据目录或 `--diagnostics-out` | 见 §9 |
| `%TEMP%\tccg15-fatal.log` | `%TEMP%` | 致命启动异常,追加写,UTF-8 无 BOM |
| `.write-probe` | 各候选数据目录 | 写探测,写完即删 |

---

## 3. 单实例与提权

### 3.1 单实例 [MUST]

- 名称常量:`Local\TccG15Modern.Instance`(会话局部命名空间)。
- `TryAcquire(name = DefaultName)`:`new Mutex(initiallyOwned: false, name, out bool createdNew)`;
  - `createdNew == false` → `mutex.Dispose()` 并返回 `null`(**不使用 `WaitOne`,只看 `createdNew`**);
  - 是 → 持有互斥体句柄(`IsOwner == true`)。
- `AcquireSingleInstance()`(在 `Start` 步骤 7,读配置之后):
  - `null` → `_log.Warn("检测到已有实例在运行,本次启动退出。")`;
  - `MessageBox.Show("TCC-G15 已经在运行(托盘区)。", "TCC-G15", OK, Information)`;
  - `Environment.Exit(0)`(**不做任何清理/不写「退出完成」日志**)。
- 释放:`Dispose()` 用 `Interlocked.Exchange` 置空后 `Mutex.Dispose()`;正常只在 `Shutdown` 最后一步。

[NOTE] 进程崩溃时内核自动回收互斥体,不存在 `%TEMP%\*.lock` 类脏状态;`TryAcquire` 也不检测「同名 mutex 存在但无人持有」的边界(仅 `createdNew`)。

### 3.2 自动提权重启 `Elevation.TryRelaunch(args, out error)` [MUST]

1. `exe = Environment.ProcessPath`;若为 `null`/空或**不以 `.exe` 结尾**(大小写不敏感)→ `error = "当前进程不是 .exe,无法提权重启。"`,`return false`。
2. 参数转发:遍历 `args`,丢弃所有与 `--elevated` **相等**(`OrdinalIgnoreCase`)的项;其余按原顺序保留;最后**追加一个** `--elevated`(因此在末尾)。
3. 启动:`new ProcessStartInfo(exe) { UseShellExecute = true, Verb = "runas", Arguments = JoinArguments(forwarded) }` → `Process.Start(info)`。
4. 成功:`error = null`,`return true`(调用方 `Program.Run` 立即 `return 0`;`HostRuntime.RestartAsAdministrator` 走另一条路径)。
5. `Win32Exception`(UAC 取消 = 1223,其它系统拒绝)→ `error = ex.Message`,`return false`;`InvalidOperationException` → 同上。
6. 调用方**不展示** `error`(`out _`),直接继续以当前权限运行(降级为只读)。

参数引用规则 `Quote(arg)`:若 `arg` 含空格或含 `"` → 用一对 `"` 包裹,并把内部 `"` 替换为 `\"`;否则原样。拼接用单个空格。反斜杠不做任何转义。

### 3.3 `RestartAsAdministrator`(设置页「一键提权重启」)[MUST]

- 取 `Environment.GetCommandLineArgs()[1..]`(全量转发,含 `--safe-mode`/`--simulate`/`--import-settings` 等);
- `Elevation.TryRelaunch(args, out error)` 失败 → `return false`(错误透传给 UI);
- 成功 → `_restarting = true`;`_dispatcher.BeginInvoke(Normal, Shutdown)`;`return true`。
  `_restarting` 让 `Shell.Closed` 处理器不触发 `Shutdown()` 的第二次执行。

### 3.4 UAC 相关可观察行为

- manifest 为 `asInvoker`,双击时**不会**自动弹 UAC;只有进程内 `runas` 才会弹。
- 取消 UAC → 继续非提权运行,并在后续 `Start` 步骤 22 提示「未以管理员身份运行」。
- 自启任务以 `HighestAvailable` 运行(§8),登录时通常不弹 UAC。
- `--simulate` / `--safe-mode` / `--no-elevate` / `--diagnostics` / `--export-settings` 均**不**触发提权。

---

## 4. 采样线程 `SamplingLoop` 与 `Watchdog`

### 4.1 构造 [MUST]

- `SamplePeriod` 来自 `AppSettings.SamplePeriodMs`(默认 1000 ms;归一化区间 500..5000)。
- `period <= TimeSpan.Zero` → `ArgumentOutOfRangeException(nameof(period), period, "period must be positive.")`。
- 线程:`new Thread(Run) { IsBackground = true, Name = "TccG15.SamplingLoop", Priority = ThreadPriority.AboveNormal }`。
- `Watchdog = new Watchdog(_clock, period)`。
- 可选回调:`onSnapshot: Action<ThermalSnapshot>`(`HostRuntime.OnSnapshot`)、`onError: Action<Exception>`(`HostRuntime.OnSamplingError`)。

### 4.2 生命周期 [MUST]

- `Start()`:
  - 已 `Dispose` → `ObjectDisposedException`;
  - 已 `Stop`(`_stopRequested == 1`)→ `InvalidOperationException("sampling loop was stopped and cannot be restarted.")`(单次使用,宿主每次都新建实例);
  - `Interlocked.CompareExchange(ref _running, 1, 0) != 0` → 直接返回(幂等);
  - `_thread.Start()`。
- 运行体:
  ```
  while (!_stopped.Wait(_period)) {
      if (!IsRunning) break;
      TickOnce();
  }
  ```
  [NOTE] 固定周期语义:`Wait(period)` 作为超时,**首拍在启动后一个完整周期**,无补偿漂移;停止时 `_stopped.Set()` 立即唤醒。
  `ObjectDisposedException` 被捕获(Dispose 与卡住线程竞争);`finally` 里 `_running = 0`。
- `Stop()`:
  1. `_stopRequested = 1`;
  2. 若 `Interlocked.Exchange(ref _running, 0) == 0` → `_stopped.Set()` 后直接返回(线程未启动);
  3. 否则 `_stopped.Set()`;**`_thread.Join(2 s)`**(超时不等)。
- `Stop` 可重复调用;`Dispose()` = `Stop()` + 置 `_disposed`;仅当 `!_thread.IsAlive` 才 `_stopped.Dispose()`(仍卡在 COM 的线程宁可让事件随进程消亡)。

### 4.3 `TickOnce()`(逐行语义)[MUST]

1. `startedAt = _clock.Now`。
2. `try`:
   1. `snapshot = _session.Tick()`;
   2. `_ticks++`;`_lastTickAtTicks = startedAt.Ticks`;`_lastGapTicks = (_clock.Now - startedAt).Ticks`;
   3. `Watchdog.Beat()`;
   4. `_onSnapshot?.Invoke(snapshot)`(**在采样线程上同步调用**,宿主负责切线程);
   5. 把 `ThermalSession` 的连续失败同步到 Stats:`sessionErrors = _session.ConsecutiveErrors`;若 `sessionErrors > 0 && sessionErrors > _lastSessionErrors` → `_errors++` 并 `_onError?.Invoke(_session.LastError ?? new InvalidOperationException("采样连续失败。"))`;`_lastSessionErrors = sessionErrors`。
3. `catch (Exception ex) when (ex is not OutOfMemoryException)`:`_errors++`;`_onError?.Invoke(ex)`。
4. 任何 `onError` 回调自身抛异常都被 `try/catch {}` 吞掉(**绝不让回调带走采样线程**)。

`Stats`:`record struct SamplingLoopStats(long Ticks, long Errors, TimeSpan? LastTickAt, TimeSpan? LastGap)`;`IsHealthy(maxErrors = 0) => Errors <= maxErrors`;内部时间戳 `-1` 表示 `null`(`ToNullableTimeSpan`)。`Period` 与 `IsRunning`(`Volatile.Read(ref _running) == 1`)为只读属性。

### 4.4 `Watchdog` [MUST]

- `Watchdog(clock, period, stallFactor = 3)`;`period <= 0` → `ArgumentOutOfRangeException`;`stallFactor = Math.Max(2, stallFactor)`(默认 3)。
- `StallThreshold = period * stallFactor`。
- `IsStalled`:从未 `Beat()`(`_lastBeat == null`)→ **`true`**;否则 `(_clock.Now - _lastBeat) > StallThreshold`(严格大于)。
- `SinceLastBeat`、`HasBeat`、`Beat()`、`Reset()`(把 `_lastBeat` 置 null,使 `IsStalled` 复归 true)。

### 4.5 宿主侧错误计数与提示合并 [MUST]

`HostRuntime.OnSamplingError(error)`(采样线程调用):

```
now = _clock.Now; _errorBurst++;
shouldLog = _errorBurst <= 5 || (now - _lastErrorLogAt) > 60s;
if (!shouldLog) return;
_lastErrorLogAt = now;
_log.Error($"采样异常(第 {_errorBurst} 次):{error.GetType().Name}: {error.Message}");
```

- `_errorBurst` 是**进程生命周期累计**值,永不重置;因此提示节奏是:前 5 次每条,之后最多 60 s 一条。
- 上限:UI 侧另有「连续失败 >= 3」的告警(§5.3),与 `_errorBurst` 相互独立。

### 4.6 关闭

`HostRuntime.Shutdown` 中 `_loop?.Stop(); _loop?.Dispose(); _loop = null;`(§5.7)。`RestartSampling()` = `Stop + Dispose` 旧实例 → 新建 → `Start()`,并写日志 `采样周期改为 {ms} ms。`(该日志在 `ApplyRuntimeSettings` 里)。

---

## 5. `HostRuntime` 职责

类型:`internal sealed partial class HostRuntime : IShellHost, IModeController, ITrayFlyoutHost, IDisposable`。
常量:`HotkeyId = 1`、`HistoryCopyForOverview = 360`、`HistoryCopyForHistoryPage = 7300`。
线程模型:**所有硬件写只发生在两类线程** —— UI 线程(用户操作/托盘/热键/设置)与采样线程(`ThermalSession.Tick` → `IModeController.TryApplyMode`);`ThermalSession` 内部有锁;会话对象本身加锁(`lock (_sync)`)发布 `Latest`。

### 5.1 快照发布(seqlock)[MUST]

采样线程 `OnSnapshot(snapshot)`:

```
Interlocked.Increment(ref _snapshotSequence);   // 变奇数 = 写入中
_pendingSnapshot = snapshot;                     // 13 字段结构体拷贝
Interlocked.Increment(ref _snapshotSequence);   // 变偶数 = 稳定
if (Interlocked.Exchange(ref _uiQueued, 1) == 0)
    _dispatcher.BeginInvoke(DispatcherPriority.Background, UpdateUi);
```

UI 线程 `ReadPendingSnapshot()`:

```
for (attempt = 0; attempt < 8; attempt++) {
    before = Volatile.Read(seq);
    if ((before & 1) != 0) { Thread.SpinWait(1); continue; }     // 正在写
    snapshot = _pendingSnapshot;
    after = Volatile.Read(seq);
    if (before == after) { _lastPublishedSnapshot = snapshot; return snapshot; }
}
return _lastPublishedSnapshot;                                   // 有界自旋后的退化路径
```

[MUST] 关键性质:写入方永不被阻塞;读取方最多自旋 8 次、每次 `SpinWait(1)`;8 次都失败时返回**上一次成功发布的快照**(初值为 `ThermalSnapshot.Empty`),绝不永久阻塞 UI。

### 5.2 UI 更新合并 [MUST]

- 采样线程每拍不再直接投递:`_uiQueued` 用 `Interlocked.Exchange(ref _uiQueued, 1)` 做「只有 0→1 才投递」的闸门,因此一帧内多次 tick 只产生一个 `UpdateUi`。
- `UpdateUi` 首行 `Interlocked.Exchange(ref _uiQueued, 0)` 先清闸门(允许下一次 tick 重新投递),随后可能读到比投递时更新的快照(合并最新值,丢中间帧)。
- 优先级 `DispatcherPriority.Background`。

### 5.3 `UpdateUi()` 逐步 [MUST]

1. `Interlocked.Exchange(ref _uiQueued, 0)`(先清闸门,允许下一次 tick 投递);`uiStarted = Stopwatch.GetTimestamp()`。
2. `snapshot = ReadPendingSnapshot()`;`viewModel = _viewModel`;为 null 直接返回(启动/退出窗口期)。
3. 历史拷贝量 `copySize = CurrentHistoryCopySize(viewModel)`:
   - `_shell` 为 null 或 `IsVisible != true` → `0`;
   - 当前页为 `History` → `max(360, viewModel.History.RequiredSamples)`;
   - 其它页 → `360`。
   `RequiredSamples` 按 `HistoryRange`:`ThirtyMinutes → 1900`、`TwoHours → 7300`、其它(10 分钟)→ `320`。
4. `_pendingHistory = copySize > 0 ? _session.History?.Recent(copySize) ?? empty : empty`(历史在 UI 线程按当前页裁,采样线程不做大块拷贝)。
5. `samplingText`:
   - 采样在跑:`$"{1000.0 / loop.Period.TotalMilliseconds:0.#} Hz · 已采样 {loop.Stats.Ticks} 次"`(1 位小数,如 `1 Hz`/`2 Hz`);
   - 否则:`采样未运行`;
   - 若 `_loop?.Watchdog.IsStalled == true` → **整体替换**为 `采样线程无响应(看门狗)`。
6. 连续错误:`consecutiveErrors = _session.ConsecutiveErrors`;
   - `> 0` → `samplingText += $" · 采样异常(连续 {consecutiveErrors} 次)"`;且首次达到 `>= 3` 时置 `_samplingWarningActive = true` 并 `_log.Warn($"采样连续失败 {consecutiveErrors} 次:风扇控制已失去数据基础。")`;
   - `== 0` 且此前告警过 → `_samplingWarningActive = false`;`_log.Info("采样已恢复。")`。
7. 待恢复模式:`restorePending = _session.RestorePending`;
   - `true` → `samplingText += " · 待恢复模式"`;
   - 上一拍为 true 而本拍为 false → `_log.Info("通道恢复,目标模式已写回硬件。")`;
   - `_lastRestorePending = restorePending`。
8. `viewModel.ApplySnapshot(snapshot, _pendingHistory, samplingText)`。
9. `LogPerf(uiStarted)`(§10.3)。
10. 采样打点(`_sampleLogIndex` 单调推进,`SampleLogTicks = [3, 10, 20]`):

    ```
    while (_sampleLogIndex < 3 && ticks >= SampleLogTicks[_sampleLogIndex]) {
        _log.Info($"采样 tick {ticks}:CPU {FormatSample(...)},GPU {FormatSample(...)},模式 {ThermalModes.ToLegacyName(snapshot.Mode)},通道 {snapshot.Health},占空比 CPU {CpuFanSpeed ?? "--"} / GPU {GpuFanSpeed ?? "--"}");
        _sampleLogIndex++;
    }
    ```

    `FormatSample(temp, rpm, percent) = $"{temp?.ToString() ?? "--"}℃/{rpm?.ToString("N0") ?? "--"}RPM/{percent?.ToString() ?? "--"}%"`(InvariantCulture;`N0` 带千位分隔,例如 `1,000`;空值写 `--`)。
11. 托盘刷新:`_tray?.Update(snapshot.CpuC, snapshot.GpuC, snapshot.CpuRpm, snapshot.GpuRpm, snapshot.Mode, _settings.CurveEnabled ? _settings.CurvePreset : null, ThemeManagerIsLight(), UiText.HealthLabel(snapshot.Health))`。
12. 失效保护边沿(两态对比 `_lastFailSafeState`):
    - `Tripped` 边沿:`if (_settings.NotifyOnFailSafe) Notify("失效保护已触发", $"温度超限,已强制切到 G 模式(CPU {TempText(cpu)} / GPU {TempText(gpu)})。", warning: true)`;无条件 `_log.Warn($"失效保护触发:CPU {TempText(cpu)} / GPU {TempText(gpu)}。")`。
    - 离开 `Tripped` 的边沿:`if (_settings.NotifyOnFailSafe) Notify("失效保护已复位", $"温度回落,已恢复到 {UiText.ModeLabel(snapshot.Mode)} 模式。")`;`_log.Info("失效保护复位。")`。
    - `_lastFailSafeState = snapshot.FailSafeState`。
13. `TempText(int? v) => v is int x ? $"{x} ℃" : "--"`。

`OnViewModelPropertyChanged`:当 `PropertyName == nameof(ShellViewModel.CurrentPage)` 且新页为 `History` → `_viewModel.History.Apply(_session.Latest, _session.History?.Recent(_viewModel.History.RequiredSamples))`(只对当前页补一次全量历史)。

### 5.4 模式 / 设置 / 曲线的应用路径

**`CreateSession()`**:`_failSafe = new FailSafeStateMachine(_clock, SettingsConversions.ToFailSafeOptions(_settings))`;`options = { SamplePeriod = ms(_settings.SamplePeriodMs), HistoryEnabled }`;`_session = new ThermalSession(_device, _clock, this, _fans, _failSafe, options, _gpuTemperature)`;`_session.SetCustomSpeeds(CpuFanSpeed, GpuFanSpeed)`;`ApplyCurvesToSession(_settings)`。
(`ThermalSessionOptions` 其它默认:`FanWriteMinInterval = 200 ms`、`FanWriteDeadband = 3`、`HistoryCapacity = 7200`。)

**`TryApplyMode(mode)`**(`IModeController`,采样线程也会调):

1. `_safeMode` → `_log.Warn($"安全模式:拒绝切换模式 {mode}。")`,`false`。
2. `ok = _device.SetMode(mode)`;失败 → `_log.Warn($"切换模式失败:{mode}(通道 {_device.Health})。")`,`false`。
3. 成功:`_settings = _settings with { Mode = mode }`;`_failSafe.NotifyUserModeChanged(mode)`;`_marker.Begin(mode)`;`TrySave(_settings)`;`_log.Info($"模式切换为 {ThermalModes.ToLegacyName(mode)}。")`;`true`。

**`ApplyMode(mode)`**(`IShellHost`,UI 线程):

1. 若 `mode == Custom && !_settings.CurveEnabled` → 先 `ApplySettings(_settings with { CurveEnabled = true })`(自定义模式的语义是「按曲线调速」)。
2. `TryApplyMode(mode)` 成功 → `_viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "手动切换")`;
3. 失败 → `Notify("模式切换失败", _safeMode ? "当前处于安全模式(只读)。" : "驱动拒绝了写入,请检查是否以管理员身份运行。", warning: true)`。

**`ApplySettings(settings)`**:

1. `normalized = SettingsNormalizer.Normalize(settings)`;每条 issue `_log.Warn($"配置被修正:{issue.Field} - {issue.Message}")`。
2. `previous = _settings`;`_settings = normalized.Settings`;`TrySave(_settings)`。
3. `ApplyRuntimeSettings(_settings, restartSampling: previous.SamplePeriodMs != _settings.SamplePeriodMs)`。
4. `_viewModel?.ApplySettings(_settings)`;`_viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "设置已生效")`;`_log.Info("设置已保存并应用。")`。

**`ApplyRuntimeSettings(settings, restartSampling)`**:

1. `_failSafe.Configure(SettingsConversions.ToFailSafeOptions(settings))`(内部 `ResetLocked`:清空计时与触发态)。
2. `_session.SetCustomSpeeds(settings.CpuFanSpeed, settings.GpuFanSpeed)`(内部夹 0..255)。
3. `ApplyCurvesToSession(settings)`。
4. 主题:`_viewModel is not null && _viewModel.Theme != settings.Theme` → `_viewModel.Theme = settings.Theme`(触发 `ThemeChanged` → `Shell.SetTheme`)。
5. 热键:
   - `settings.HotKeyEnabled`:
     - `_hotkey is null || _hotkey.VirtualKey != settings.HotKeyVk || (int)_hotkey.Modifiers != settings.HotKeyModifiers` → `RegisterHotkey(settings.HotKeyVk, (HotkeyModifiers)settings.HotKeyModifiers, notify: false)`;
   - 否则:`_hotkey?.Dispose(); _hotkey = null`(**必须真正置空**,否则「关→开」永远不会重新注册)。
6. `restartSampling` → `RestartSampling()` + `_log.Info($"采样周期改为 {settings.SamplePeriodMs} ms。")`。

**`ApplyCurvesToSession(settings)`**:遍历 `_fans`,只处理 `Role ∈ {Cpu, Gpu}`:
- `!settings.CurveEnabled` → 对每个风扇 `_session.SetCurve(fan.FanId, null)`(清空);
- 否则 `_session.SetCurve(fan.FanId, SettingsConversions.ForRole(settings, fan.Role))` —— 同角色的多个风扇共用一条曲线;`ForRole` 在节点 `< 2` 时回退预设(`curvePreset`:`"静音"→Quiet`、`"性能"→Performance`、其它→Balanced),名称 `CPU 自定义`/`GPU 自定义`。

**`ApplyCurve(role, curve)`**(`IShellHost`):

- `curve is null` → `_settings with { CurveEnabled = false }`(**忽略 role**);
- 否则 `role == Cpu` → `CpuCurve = ToPoints(curve)`、`CurveEnabled = true`;其余(含 `Gpu`/`Unknown`)→ `GpuCurve = ToPoints(curve)`、`CurveEnabled = true`。
- 然后:`_settings = updated`;`TrySave`;`ApplyCurvesToSession(updated)`;`_viewModel?.ApplySettings(updated)`;`_log.Info($"曲线已保存({role}):{(curve is null ? "清除" : curve.Points.Count + " 个节点")}。")`。
- [NOTE] 不切模式、不动 `_failSafe`、不发快照。

**`ApplyCustomCurve(cpu, gpu)`**:

1. `ArgumentNullException.ThrowIfNull` 两个参数。
2. `_safeMode` → 返回 `"当前处于安全模式(只读),无法切换到自定义模式。"`。
3. `updated = _settings with { CurveEnabled = true, CpuCurve = ToPoints(cpu), GpuCurve = ToPoints(gpu) }`。
4. `ApplySettings(updated)`。
5. `TryApplyMode(Custom)` 失败 → `_log.Warn("自定义模式写入失败:曲线已保存,但驱动拒绝切换。")`;返回 `"曲线已保存,但驱动拒绝切到自定义模式。可稍后重试,或先改用均衡/G 模式。"`。
6. 成功 → `_viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "自定义曲线已生效")`;`latest = _session.Latest`;
   `_log.Info($"自定义曲线已生效:CPU {DutyText(latest.CpuC, updated, Cpu)} / GPU {DutyText(latest.GpuC, updated, Gpu)}。")`;返回 `null`。
   `DutyText(tempC, settings, role)`:温度 null → `"--"`;否则 `curve = ForRole(settings, role)`,`duty = new CurveEvaluator(curve).Interpolate(temp)`,`$"{temp}℃→{duty * 100 / 255}%"`(整数除法)。

**`TrySetHotkey(vk, modifiers)`**:见 §7.4。

### 5.5 窗口:创建、几何、关闭语义

**`CreateShell(viewModel)`**:

1. `new Shell()`;`shell.Attach(viewModel)`(挂 DataContext、订阅 `ThemeChanged`/`PropertyChanged`/`CustomCurveRequested`、应用主题)。
2. 尺寸:仅当 `WindowWidth` 与 `WindowHeight` 都非 null 且 `width >= 960 && height >= 620` 才赋值(否则保留 XAML 默认)。
3. 位置:仅当 `WindowX`、`WindowY` 都非 null → `WindowStartupLocation = Manual; Left = x; Top = y;`。
4. `shell.Closed += (_, _) => { if (!_restarting && !_disposed) Shutdown(); }`。

**`SaveWindowGeometry()`**:`_shell` 为 null 直接返回;取 `shell.CurrentBounds`(= `(Left, Top, RestoreBounds.Width > 0 ? RestoreBounds.Width : Width, RestoreBounds.Height > 0 ? RestoreBounds.Height : Height)`),四值 `Math.Round` 转 `int`(默认银行家舍入)写入 `_settings` 并 `TrySave`。被调用于:`RequestClose` 最小化路径、`Shutdown`。

**`RequestClose()`**(`IShellHost`,窗口关闭被请求时):

1. `_allowExit` → `true`。
2. `preference = _settings.MinimizeOnClose`;为 `null` → `AskMinimizePreference()` 并把答案持久化(`TrySave`)。
   `AskMinimizePreference()`:`MessageBox.Show("关闭窗口时最小化到托盘(后台继续监控温度)?\n\n选「否」则关闭窗口即退出程序。", "TCC-G15", YesNoCancel, Question)`;`Yes → true`、`No → false`、其它(`Cancel`/关闭)→ **`true`**。
3. `preference == true` → `_dispatcher.BeginInvoke(Background, () => { SaveWindowGeometry(); _shell?.Hide(); _tray?.ShowBalloon("TCC-G15 仍在运行", "采样与失效保护继续在后台工作;从托盘图标可以重新打开。"); })`;返回 `false`(**不退出**)。
4. 否则返回 `true`(真正关闭)。

`Shell.OnClosing` 侧的配合:`_closeAllowed` 为 false 时调 `ViewModel.RequestClose()`;返回 false → `e.Cancel = true; Hide();`;返回 true → `_closeAllowed = true`。`AllowClose()` 只置 `_closeAllowed = true`(宿主强制关闭时绕过拦截)。

**`RequestExit()`**(托盘「退出」):

1. `_allowExit = true`;`_shell?.AllowClose()`;
2. `BeginInvoke(Normal, () => { _shell?.Close(); Shutdown(); })`。

**`ShowWindow(page)`**:

- `_shell` null → 返回;
- `Enum.TryParse(page, ignoreCase: true, out AppPage parsed)` 成功 → `_viewModel.CurrentPageKey = parsed`(失败静默忽略,不报错);
- `_shell.Show()`;若 `WindowState == Minimized` → `Normal`;`Activate()`;`Topmost = true; Topmost = false;`(强制前置);`Focus()`。

**`ToggleWindow()`**:`IsVisible && WindowState != Minimized` → `Hide()`;否则 `ShowWindow(_viewModel?.CurrentPageKey.ToString() ?? "Overview")`。

### 5.6 托盘 / 热键 / 通知的宿主侧接线

- `CreateTray()`:
  - `_tray = new TrayService(ThemeManagerIsLight(), _usingSimulator)`;
  - `ShowRequested → ShowWindow("Overview")`;`ToggleWindowRequested → ToggleWindow()`;`CycleModeRequested → CycleMode()`;`MenuRequested → _trayFlyout?.Show()`(空条件调用,flyout 未建时忽略);
  - `_autostartEnabled = AutostartTask.Exists(out _)`(**启动时同步执行一次 schtasks 查询**);
  - `_trayFlyout = new TrayFlyoutController(this, _dispatcher)`;
  - 初始刷新:`_tray.Update(null, null, null, null, _settings.Mode, null, ThemeManagerIsLight(), "正在采样…")`。
- `ITrayFlyoutHost` 实现:`GetStatus()` 组装 `TrayStatus(CpuC, GpuC, CpuRpm, GpuRpm, Mode, CurveEnabled ? CurvePreset : null, UiText.HealthLabel(Health), _autostartEnabled, _usingSimulator)`;`ApplyMode`/`ShowWindow`/`TrySetAutostart`/`RequestExit` 直接转调宿主方法。
- `Notify(title, message, warning)`:仅当 `_tray is not null` 才 `_tray.ShowBalloon(...)`;因此启动早期(托盘未建)的提示会被**静默丢弃**。
- `ThemeManagerIsLight()`:`ThemeManager.IsSystemLight()`(`HKCU\...\Themes\Personalize\AppsUseLightTheme == int != 0`),`IOException|UnauthorizedAccessException|SecurityException` → `false`。
- `OpenFolder(path)`:`Directory.CreateDirectory` + `Process.Start(new ProcessStartInfo("explorer.exe", $"\"{path}\""){ UseShellExecute = true })`;`IOException|Win32Exception` → `_log.Warn("打开目录失败:" + ex.Message)`。
- `CycleMode()`(托盘中键):`Custom → Balanced`、`Balanced → GMode`、其它 → `Custom`,然后 `ApplyMode(next)`。

### 5.7 退出路径 `Shutdown()`(全部清理步骤,严格顺序)[MUST]

前置:`if (_disposed) return;` → `_disposed = true; _allowExit = true; _log.Info("正在退出…");`

1. `_loop?.Stop(); _loop?.Dispose(); _loop = null;`
2. `_hotkey?.Dispose(); _hotkey = null; _hotkeyBackend?.Dispose(); _hotkeyBackend = null;`
3. `ThemeManager.StopWatching();`(退订 `SystemEvents.UserPreferenceChanged`)
4. `_tray?.Dispose(); _tray = null;`(隐藏并释放 `NotifyIcon`,销毁最后一个图标句柄)
5. `SaveWindowGeometry();`(窗口仍在)
6. `if (!_safeMode) _device.SetMode(ThermalMode.Balanced);` —— **退出恢复:绝不把风扇留在自定义占空比上**;安全模式跳过。
7. `_marker.Clear();`(清除脏状态标记)
8. `_session.History?.Clear();`
9. `_device.Dispose();`(释放通道/COM)
10. `_gpuTemperature?.Dispose(); _gpuTemperature = null;`(NVML shutdown)
11. `_singleInstance?.Dispose(); _singleInstance = null;`

`catch (Exception ex) when (ex is not OutOfMemoryException)` → `_log.Error("退出清理异常:" + ex)`。
`finally`:

1. `_log.Info($"=== 退出完成(运行 {_uptime.Elapsed:hh\\:mm\\:ss}) ===")`;
2. `_log.Dispose();`
3. `_application?.Shutdown();`

[NOTE] 顺序不可随意调整:`_log.Dispose()` 之后任何日志都是 no-op(因此「退出完成」是最后一条日志);`_tray` 在 `SaveWindowGeometry` 之前释放(提示气泡可能因托盘消失而不显示);`_shell` 不清空(几何保存依赖它)。
`Dispose()` = `if (!_disposed) Shutdown();`(幂等,`OnExit`/`OnDomainUnhandledException`/`OnSessionEnding` 都会调)。

### 5.8 崩溃 / 会话结束 / 脏状态恢复

- 进程被杀/崩溃/断电 → `session.marker` 残留 → 下次启动 `RestoreDirtyState()`:
  1. `_marker.TryReadDirty(out previous)`:
     - 真 → `_log.Warn($"检测到上次未正常退出(标记模式 {ThermalModes.ToLegacyName(previous)}),恢复 Balanced。")`;
     - 非安全模式 → `_device.SetMode(Balanced)`;`_settings = _settings with { Mode = Balanced }`;`TrySave(_settings)`;
     - 无论是否安全模式 → `_marker.Clear()`。
  2. `!_safeMode` → `modeWriteOk = _device.SetMode(_settings.Mode)`,日志:
     `模式写入 {ThermalModes.ToLegacyName(_settings.Mode)}:{成功|失败},USTT(160)={可用|不可用(回退 151)|未探测}`
     (`_device.UsttBalancedWorks is bool w`:`w ? "可用" : "不可用(回退 151)"`,null → `"未探测"`)。
  3. `_safeMode` → `_log.Warn("安全模式:不写任何硬件(模式/占空比)。")`。
  4. `_marker.Begin(_settings.Mode)`(无论如何都会重建标记)。
- `SessionEnding`(注销/关机):仅 `Dispose()`(即完整 `Shutdown`),异常吞掉;不阻止关机。
- `AppDomain.UnhandledException`:仅 `Dispose()`,异常吞掉。

### 5.9 其他宿主能力

**`ExportHistoryCsv(path, out error)`**:

- 取 `_session.History?.Recent(7300)`;表头 `seconds,cpu_c,gpu_c,cpu_rpm,gpu_rpm,mode`;
- 每行:`At.TotalSeconds.ToString("0.###")`,空值写空串;`mode` 用 `ThermalModes.ToLegacyName`;InvariantCulture。
- `File.WriteAllText(path, text, UTF8Encoding(false))`;成功 → `_log.Info($"历史已导出:{path}({samples.Count} 点)")`、`true`;
- `IOException|UnauthorizedAccessException` → `error = "写文件失败:" + msg`;`_log.Warn("导出历史失败:" + msg)`;`false`。

**`ExportSettings(path, out error)`**:`_store.SaveTo(path, _settings)`;失败 `error = "导出失败:" + msg`;不写日志。

**`ImportSettings(path, out error)`**:`JsonSettingsStore.TryLoadFrom(path, out error)`;`null` → `false`;否则 `ApplySettings(imported)` → `true`。

**`TrySave(settings)`**:`_store.Save`;`IOException|UnauthorizedAccessException` → `_log.Warn("保存配置失败:" + msg)`。

**`ReadCpuName()`**:读 `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0` 的 `ProcessorNameString`;null/空白 → `null`;
正则 `(i[3579]-[0-9]{3,5}[A-Za-z]{0,3}|Ryzen\s+\d+\s+\w+)`(IgnoreCase)命中则用匹配值,否则 `raw.Trim()`;`SecurityException|UnauthorizedAccessException|IOException` → `null`。

**`ReadSystemIdentity()`**:`HKLM\HARDWARE\DESCRIPTION\System\BIOS` 的 `SystemManufacturer`、`SystemProductName`、`BIOSVersion`;
`device = string.Join(' ', [manufacturer, product] 去掉空白项).Trim()`,空则 `null`;bios 空白则 `null`;异常同上 → `(null, null)`。

**`ShortGpuName(name)`**:空白 → `null`;依次移除 `NVIDIA `、`GeForce `、` Laptop GPU`(均大小写不敏感)后 `Trim()`,结果空则回退原名。

**`LogError(message)`** = `_log.Error(message)`(给 `HostApp` 兜底用)。

### 5.10 `GetDiagnostics()`(界面诊断页模型)

数据:

- `fans`(`FanDiagnosticRow`):每个 `FanDescriptor` → `(DisplayName, FanId.ToString(), RoleSourceText, Sensors = SensorIds.Count == 0 ? "--" : string.Join(", ", ids), Rpm = (isCpu ? CpuRpm : GpuRpm)?.ToString("N0") ?? "--", Percent, Commanded)`。
- `channel`(`ChannelDiagnosticRow` 列表,顺序固定):
  1. `WMI 类` = `root\WMI:AWCCWmiMethodFunction`
  2. `通道健康度` = `{stats.Health}({模拟后端|真实硬件})`
  3. `读取 / 写入 / 失败` = `{stats.Reads} / {stats.Writes} / {stats.Failures}`
  4. `USTT 均衡补丁(160)` = `可用(优先使用 160)` / `不可用(回退 151)` / `尚未探测`
  5. `GPU 温度源` = `NVML · {Name ?? "NVIDIA GPU"}` 或 `AWCC(驱动侧不可用)`
  6. `当前模式` = `ThermalModes.ToLegacyName(_settings.Mode)`
  7. `失效保护` = `启用({TriggerDelaySeconds}s 触发 / {ResetDelaySeconds}s 复位)` 或 `已关闭`
  8. `管理员权限` = `是` / `否(写操作可能被拒绝)`
  9. `安全模式` = `开(--safe-mode,只读)` / `关`
  10. `配置 / 日志` = `{_store.Path} · {LogDirectory}`
- `hint`:`_fans.Count == 0` → `没有发现风扇:驱动缺失、非 Dell 机器,或需要管理员权限。可用 --simulate 演示。`;否则 → `fanId→角色来自「关联传感器证据 > 机型提示表」;若显示「Fan N」说明证据不足,请把本页报告贴回以便补表。`
- Markdown(`Markdown` 字段,`\n` 行尾):

  ```
  # TCC-G15 Modern 诊断报告(界面)

  - 时间:{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz}
  - 版本:{AssemblyVersion.ToString(3) ?? "0.0.0"} · 模拟:{bool} · 安全模式:{bool}
  - 机型:{_viewModel?.DeviceText ?? "未知"} · {_viewModel?.BiosText ?? "BIOS 未知"}
  - CPU/GPU:{FormatTemperature(CpuC)} / {FormatTemperature(GpuC)}
  - 模式:{legacy} · 失效保护:{snapshot.FailSafeState}

  | 风扇 | fanId | 角色依据 | 传感器 | RPM | 转速% | 占空比 |
  |---|---|---|---|---|---|---|
  | {Name} | {FanId} | {RoleSource} | {Sensors} | {Rpm} | {Percent} | {Commanded} |

  ## 通道

  - {Name}:{Value}
  ```

  `FormatTemperature(v) = v is int x ? $"{x} ℃" : "--"`;`RoleSourceText`:`Sensor→关联传感器`、`Hint→机型提示表`、`Conflict→证据冲突`、其它→`未知`。

---

## 6. 托盘

### 6.1 图标渲染 `TrayIconRenderer.Render(size, temperature, mode, lightTaskbar)` [MUST]

1. `pixels = Math.Clamp(size, 12, 64)`;`new Bitmap(pixels, pixels)`;`Graphics.SmoothingMode = AntiAlias`;`TextRenderingHint = ClearTypeGridFit`;`Clear(Transparent)`。
2. 调色板(与主题语义色镜像,不读 WPF 资源):

   | 名称 | 值 |
   |---|---|
   | `DarkBase` | `#161B22` |
   | `LightBase` | `#F3F5F8` |
   | `TextOnDark` | `#E6EDF3` |
   | `TextOnLight` | `#1F2328` |
   | `Accent`(均衡/其它) | `#4C8DFF` |
   | `GMode` | `#FF6B35` |
   | `Warn` | `#D29922` |
   | `Danger` | `#F85149` |
   | `Muted`(自定义) | `#9BA7B4` |

   `baseColor = light ? LightBase : DarkBase`;`textColor = light ? TextOnLight : TextOnDark`;`modeColor = ModeColor(mode)`(`GMode→GMode`、`Custom→Muted`、其它→`Accent`)。
3. 圆角底盘:`radius = max(2, pixels * 0.22)`,矩形 `(0, 0, pixels-1, pixels-1)`;`FillRoundedRectangle` 实现:先 `diameter = min(radius*2, min(width, height))`,再 4 段 `AddArc`(`180/270/0/90` 起角、各 90°)+ `CloseFigure` + `FillPath`。
4. 温度数字:**仅当 `pixels >= 20` 且 `temperature is int`**:
   - `digits = temp.ToString()`(可能含负号);
   - 字号:`len >= 3 → pixels * 0.42`、`len == 2 → pixels * 0.52`、`len == 1 → pixels * 0.60`(Pixel 单位,`Segoe UI` + `Bold`);
   - 颜色 `ColorForTemperature(temp)`:`>= 95 → Danger`、`>= 85 → Warn`、否则 `textColor`;
   - 居中 `StringFormat { Alignment = Center, LineAlignment = Center }`,绘制矩形 `(0, -pixels * 0.06, pixels, pixels)`(整体略上移)。
5. 底部模式色条:`stripHeight = max(2, pixels * 0.16)`;`inset = pixels * 0.22`;矩形 `(inset, pixels - stripHeight - pixels*0.12, pixels - inset*2, stripHeight)`,圆角 `stripHeight / 2`。
6. 12..19 px 不画数字(只保留底盘 + 色条)。

`TrayService.UpdateIcon`:`size = Forms.SystemInformation.SmallIconSize.Width`(**DPI 感知,如 100% → 16、150% → 24**);渲染 → `bitmap.GetHicon()` → `Icon.FromHandle(h)` 赋给 `NotifyIcon.Icon` → 销毁**上一个** `_iconHandle`(`DestroyIcon`)→ 记住新句柄与 `(_renderedTemperature, _renderedMode)`。

### 6.2 tooltip 文本与截断 [MUST]

```
有 CPU 与 GPU 温度:
  "CPU {c} ℃ · {cpuRpm}\nGPU {g} ℃ · {gpuRpm}\n模式:{ModeLabel(mode)}{(curveName 非空 ? $"(曲线:{curveName})" : "")}{(_simulate ? "\n[模拟后端]" : "")}"
否则:
  "TCC-G15:读不到温度"
```

- `{rpm}` = `rpm is int v ? $"{v:N0} RPM" : "-- RPM"`。
- `ModeLabel`:`Custom→自定义`、`GMode→G 模式`、`Balanced→均衡`、其它→`mode.ToString()`。
- 截断:**`tooltip.Length > 120` → 取前 120 个字符**(直接字符切片,不加省略号)。
- 仅当与 `_lastTooltip` 不同才赋值;`ArgumentException`(长度/格式被系统拒绝)→ 回退 `_notifyIcon.Text = "TCC-G15"`,`_lastTooltip = "TCC-G15"`。
- 图标刷新闸门:`digit = cpuTemp`;若 `digit == _renderedTemperature && mode == _renderedMode && light == _renderedLight` → **直接 return**(连图标都不重画);
  [NOTE] 初始哨兵值:`_renderedTemperature = int.MinValue`、`_renderedMode = (ThermalMode)255`、`_renderedLight` = 构造参数。因此 GPU 温度变化不影响图标(图标只承载 CPU 温度)。

### 6.3 鼠标语义 [MUST]

`NotifyIcon.MouseClick`:

| 按键 | 事件 | 宿主行为 |
|---|---|---|
| 左键 | `ShowRequested`? 不 —— `ToggleWindowRequested` | `ToggleWindow()`(可见且非最小化 → 隐藏;否则 `ShowWindow(当前页)` + 强制前置) |
| 中键 | `CycleModeRequested` | `CycleMode()`(`Custom→Balanced→G→Custom`) |
| 右键 | `MenuRequested` | `_trayFlyout?.Show()`(WPF 自绘弹出层) |

`NotifyIcon.MouseDoubleClick` + 左键 → `ShowRequested` → `ShowWindow("Overview")`。
[NOTE] WinForms `NotifyIcon` 的 `MouseClick` 来自 `WM_LBUTTONUP`,`MouseDoubleClick` 来自 `WM_LBUTTONDBLCLK`。因此左键双击的可观察序列是「`MouseClick`(第 1 次抬起)→ `MouseDoubleClick` → 第 2 次抬起又触发一次 `MouseClick`」,即 `Toggle → Show("Overview") → Toggle`(净效果仍可能停在显示或隐藏)。复刻时按「每次 `MouseClick` 都 Toggle」实现,不要「修正」成只 Show。

[NOTE] `TrayService.Update(...)` 的第 8 个参数 `deviceHealth` **在方法体内完全未使用**(健康度只经 `ITrayFlyoutHost.GetStatus()` 进入弹出层)。复刻时保留这个「传入即丢弃」的签名与行为。

`NotifyIcon` 初始:`Visible = true`、`Text = "TCC-G15"`、构造末尾 `UpdateIcon(null, ThermalMode.Balanced)`。

### 6.4 弹出层 `TrayFlyoutController` 定位 / 焦点 / 关闭 [MUST]

`Show()`:

1. 非 UI 线程 → `BeginInvoke(Show)` 递归重入,返回。
2. 已可见(`_window is { IsVisible: true }`)→ `_window.Close()` 并返回(**切换语义**:再次右键关闭)。
3. `Environment.TickCount64 - _lastClosedTicks < 150`(`ReopenSuppressMs`)→ 直接返回(防「刚关又开」)。
4. `var vm = new TrayMenuViewModel(_host); vm.Apply(_host.GetStatus());`(每次打开新建 VM,状态即时)。
5. 新建 `TrayFlyoutWindow { DataContext = vm, Left = -20000, Top = -20000 }`(先放到屏幕外避免闪一下);`window.Closed += OnWindowClosed`。
6. `try`:
   1. `Show()`;`UpdateLayout()`(为了拿到 `ActualWidth/ActualHeight`);
   2. `Position(window)`(见下);
   3. `Activate()`;
   4. `FocusFirst()` = `ShowWindowButton.Focus()`(焦点落在「显示主窗口」);
   5. 挂 `Deactivated` → `try { window.Close(); } catch (InvalidOperationException) {}`(失焦即关;退出期的重复 `Deactivated` 忽略);
   6. `_window = window`;
7. `catch (Exception ex) when (ex is not OutOfMemoryException)`:`try { window.Close(); } catch (InvalidOperationException) {}`(出错也不把进程带走)。

`Position(window)`(单位混算,照抄):

```
anchor = Forms.Cursor.Position                     // 设备像素
screen = Forms.Screen.FromPoint(anchor)
dpi = VisualTreeHelper.GetDpi(window)
scaleX = dpi.DpiScaleX <= 0 ? 1 : dpi.DpiScaleX
scaleY = dpi.DpiScaleY <= 0 ? 1 : dpi.DpiScaleY
width = window.ActualWidth; height = window.ActualHeight
left = anchor.X / scaleX
top  = anchor.Y / scaleY + 8
areaLeft   = screen.WorkingArea.Left   / scaleX + 8
areaTop    = screen.WorkingArea.Top    / scaleY + 8
areaRight  = screen.WorkingArea.Right  / scaleX - 8
areaBottom = screen.WorkingArea.Bottom / scaleY - 8
if (top + height > areaBottom) top = anchor.Y / scaleY - height - 8     // 下方放不下→翻到光标上方
left = Clamp(left, areaLeft, Max(areaLeft, areaRight - width))
top  = Clamp(top,  areaTop,  Max(areaTop,  areaBottom - height))
window.Left = left; window.Top = top
```

`OnWindowClosed`:退订 `Closed`;`_window = null`;`_lastClosedTicks = Environment.TickCount64`。
`Dispose()`:取出并置空 `_window`,退订后 `Close()`(`InvalidOperationException` 吞)。

窗口本体(`TrayFlyoutWindow`)行为:`Width = 320`、`SizeToContent = Height`、无边框、`AllowsTransparency`、透明背景、`ShowInTaskbar=false`、`Topmost=true`、`NoResize`、`WindowStartupLocation=Manual`、`Focusable`、`Title="TCC-G15 托盘菜单"`;`KeyboardNavigation.SetTabNavigation(Cycle)`;`PreviewKeyDown`:`Esc` → `Close()`(handled),方向键 → `MoveFocus(TraversalRequest(dir))`(成功则 handled);
`Loaded` 动画:`!SystemParameters.ClientAreaAnimation` → 直接 `Root.Opacity=1`、`RootTransform.Y=0`;否则 `Root` 不透明度 0→1(120 ms,`QuadraticEase EaseOut`)与 `Y` 4→0(120 ms,同缓动)。

### 6.5 弹出层内容与命令清单 [MUST]

布局(自上而下):`Grid.Margin = 10` 包裹 `GlassSurface(CornerRadius 16, Padding 14, SolidBackground=CardBg, SolidBorder=Stroke, ShowGlow=False)`。

| 区块 | 元素 | 绑定/命令 → 行为 |
|---|---|---|
| 标题 | `Text.H2` "TCC-G15 Modern" | — |
| 健康 | 7×7 椭圆(`HealthBrush`)+ `HealthText` | `status.Health ?? "状态未知"`;温度全空 → 警告色,否则正常色 |
| 分隔线 | `TraySeparator` | — |
| CPU 卡 | "CPU" / `CpuText` / `CpuDetail` | `CpuText = {v} ℃` 或 `-- ℃`;`CpuDetail = {rpm:N0} RPM` 或 `-- RPM`;温度画刷 `ThemeBrushes.ForTemperature(CpuC, isCpu: true)` |
| GPU 卡 | 同上 | `isCpu: false` |
| 分隔 | 分隔线 + caption "热模式" | — |
| 模式 | 3 个 `RadioButton`(GroupName `TrayMode`,ChipButton,`IsChecked` OneWay) | 自定义 → `CustomModeCommand`;均衡 → `BalancedModeCommand`;G 模式 → `GModeCommand`;三者都走 `SetMode(mode)` = `_host.ApplyMode(mode); Apply(_host.GetStatus());` |
| 曲线说明 | `CurveText` 居中 caption | `CurveName` 空白 → `固定占空比`,否则 `曲线 · {CurveName}` |
| 分隔 + 导航 | `TrayNavButton` × 3 | `显示主窗口`(图标 `E737`)→ `_host.ShowWindow("Overview")`;`风扇曲线`(`E9D9`)→ `ShowWindow("Curve")`;`温度历史`(`E81C`)→ `ShowWindow("History")` |
| 分隔 + 自启 | "开机自启" 文本 + `ToggleSwitch`(`CheckBox`,`IsChecked` TwoWay) | 见下方「自启开关流程」 |
| 模拟标记 | caption "模拟后端(演示数据)" | 仅 `Simulated == true` 可见 |
| 状态行 | `StatusMessage`(Warn 色,可换行) | 仅 `HasStatusMessage` 可见 |
| 分隔 + 退出 | `GhostButton` "退出 TCC-G15"(Danger 前景) | `_host.RequestExit()` |

`TrayMenuViewModel` 详情:

- 命令构造:`ShowWindowCommand → ShowWindow("Overview")`、`CurveCommand → "Curve"`、`HistoryCommand → "History"`、`CustomModeCommand/BalancedModeCommand/GModeCommand → SetMode(...)`、`ExitCommand → _host.RequestExit()`。
- `Apply(status)`:保存状态、`_autostart = status.Autostart`、清空 `_statusMessage`、`OnPropertyChanged(null)`(全量刷新)。
- 自启开关流程(乐观更新):
  1. setter 变化时:`_autostart = value`;`version = ++_autostartVersion`;`_statusMessage = value ? "正在启用开机自启…" : "正在禁用开机自启…"`;同步 3 个属性通知;`_ = ApplyAutostartAsync(value, version)`。
  2. `ApplyAutostartAsync` 在 `Task.Run` 里调 `_host.TrySetAutostart(enabled, out failure)`(**schtasks 不阻塞 UI**)。
  3. 若 `version != _autostartVersion` → 丢弃结果(防止连点乱序)。
  4. 失败 → `_autostart = !enabled`(回滚)。
  5. 文案:成功 → `已启用开机自启。` / `已禁用开机自启。`;失败 → `自启设置失败:{error ?? "未知原因"}`。
- `IsCustom/IsBalanced/IsGMode` 由 `_status.Mode` 派生;`Simulated`、`HasStatusMessage` 为直读。

### 6.6 气泡通知 [MUST]

`ShowBalloon(title, text, warning)`:

```
_notifyIcon.ShowBalloonTip(4000, title, text, warning ? ToolTipIcon.Warning : ToolTipIcon.Info);
```

`InvalidOperationException` 吞掉(资源管理器重启导致托盘不可用);通知不是关键路径。
`Dispose()`:`Visible = false` → `Dispose()` → 销毁残留 `_iconHandle` 并置零。

宿主发出的全部气泡(标题 / 正文 / 是否警告):

| 触发 | 标题 | 正文 | warning |
|---|---|---|---|
| 热键注册失败(启动) | `快捷键不可用` | `_lastHotkeyError ?? "注册失败"` | ✓ |
| 热键注册失败(改键,notify=true 时) | `快捷键不可用` | error 或 `注册失败` | ✓ |
| 模式切换失败 | `模式切换失败` | 安全模式 → `当前处于安全模式(只读)。`;否则 → `驱动拒绝了写入,请检查是否以管理员身份运行。` | ✓ |
| 失效保护触发 | `失效保护已触发` | `温度超限,已强制切到 G 模式(CPU {t} / GPU {t})。`(`--` 表示无值) | ✓ |
| 失效保护复位 | `失效保护已复位` | `温度回落,已恢复到 {ModeLabel} 模式。` | ✗ |
| 迁移旧配置 | `已迁移旧版设置` | `配置来自旧版 TCC-G15;原注册表键保持不动,随时可以退回去。` | ✗ |
| 非管理员 | `未以管理员身份运行` | `温度可能读不到、模式切换会被驱动拒绝。可在「设置」里一键提权重启。` | ✗ |
| 旧版自启任务 | `检测到旧版自启任务` | `任务计划里还有旧版 TCC_G15。建议在「任务计划程序」中禁用,避免两个程序同时控制风扇。` | ✓ |
| 热键切换模式成功 | `已切换模式` | `{ModeLabel} · CPU {v} ℃ / GPU {v} ℃`(`--` 兜底) | ✗ |
| 关闭窗口 → 最小化 | `TCC-G15 仍在运行` | `采样与失效保护继续在后台工作;从托盘图标可以重新打开。` | ✗ |

---

## 7. 热键

### 7.1 默认值与存储 [MUST]

- 默认 `HotKeyVk = 0x80`(F17 / Dell G 键;`HotkeyService.DefaultHotkeyVirtualKey`),`HotKeyModifiers = 0`(`None`),`HotKeyEnabled = true`。
- 修饰位掩码与 Win32 一致:`Alt = 0x01`、`Control = 0x02`、`Shift = 0x04`、`Win = 0x08`;配置里只存整数(归一化 0..15)。
- 注册 id 固定 `HotkeyId = 1`。
- 显示名 `UiText.HotkeyName(vk, modifiers)`:修饰位按 `Ctrl`(2)→`Alt`(1)→`Shift`(4)→`Win`(8) 顺序拼,再拼键名;键名 `0x80 → "F17"`、`0x70..0x87 → "F{n}"`、`0x41..0x5A`/`0x30..0x39 → 字符`、其它 `"0x{VK:X2}"`;`modifiers <= 0` 时只返回键名。

### 7.2 后端 `WindowHotkeyBackend`(`IHotkeyBackend`)[MUST]

- 构造:`new HwndSource(new HwndSourceParameters("TccG15.HotkeyWindow") { Width = 0, Height = 0, WindowStyle = 0, ExtendedWindowStyle = 0 })`;`AddHook(WndProc)`。只收消息、不显示。
- 常量:`WM_HOTKEY = 0x0312`;`MOD_NOREPEAT = 0x4000`。
- `TryRegister(id, vk, modifiers, onPressed, out error)`:
  1. 已 `Dispose` → `ObjectDisposedException.ThrowIf`;
  2. `Unregister(id)`(同 id 先注销,保证「改热键」真的生效);
  3. `mods = (uint)modifiers`;**仅当 `mods != 0`** 才 `mods |= MOD_NOREPEAT`(裸键不带 norepeat);
  4. `RegisterHotKey(hwnd, id, mods, vk)` 失败 → `Marshal.GetLastWin32Error()` 映射:
     - `1409` → `该组合已被其它程序占用(错误 1409)。`
     - `1400` → `热键无效(错误 1400)。`
     - 其它 → `RegisterHotKey 失败(错误 {code})。`
     → `false`;
  5. 成功 → `_callbacks[id] = onPressed; error = null; true`。
- `Unregister(id)`:`_callbacks.Remove(id)` 成功才 `UnregisterHotKey`;已 `Dispose` 直接返回。
- `WndProc`:非 `WM_HOTKEY` 直接返回;取 `wParam.ToInt32()` 查表,命中 → `handled = true`,执行回调并**吞掉所有异常**(异常绝不穿过窗口过程)。
- `Dispose`:对 `_callbacks.Keys.ToArray()` 逐个 `UnregisterHotKey`,`Clear`,`RemoveHook`,`_source.Dispose()`,`_disposed = true`(幂等)。

### 7.3 `HotkeyService` [MUST]

- 构造 `(backend, virtualKey, onPressed, modifiers = None, id = 1)`;backend/onPressed 为 null → `ArgumentNullException`。
- `TryRegister(out error)`:
  1. 已 `Dispose` → `ObjectDisposedException`;
  2. 已注册 → `error = "热键已注册。"` 且 `true`(**注意是成功**);
  3. `VirtualKey is < 0x01 or > 0xFE` → `error = $"热键码 0x{VirtualKey:X2} 非法(应为 0x01..0xFE)。"`,`false`;
  4. 后端失败 → `error ??= $"注册热键 {DescribeModifiers(Modifiers)}0x{VirtualKey:X2} 失败(通常是被其它程序占用)。"`,`false`(`DescribeModifiers` 返回 `Ctrl+`/`Alt+`/`Shift+`/`Win+` 的串联);
  5. 成功 → `_registered = true; error = null; true`。
- `Unregister()`:未注册直接返回;否则 `backend.Unregister(Id)` + `_registered = false`。
- `Dispose()`:幂等,`Unregister()` 后置 `_disposed`。

### 7.4 宿主注册/改键/回滚 [MUST]

`RegisterHotkey(vk, modifiers, notify)`(统一入口,先释放旧实例):

```
_hotkeyBackend ??= new WindowHotkeyBackend();
_hotkey?.Dispose(); _hotkey = null;                       // 旧 service 不再持有宿主回调
service = new HotkeyService(_hotkeyBackend, vk, ToggleModeFromHotkey, modifiers, HotkeyId);
if (service.TryRegister(out error)) {
    _hotkey = service; _lastHotkeyError = null;
    _log.Info($"热键已注册:{modifiers}+0x{vk:X2}。");
    return true;
}
_lastHotkeyError = error; service.Dispose();
_log.Warn("热键注册失败:" + error);
if (notify) Notify("快捷键不可用", error ?? "注册失败", warning: true);
return false;
```

`TrySetHotkey(virtualKey, modifiers)`(设置页录制结束调用):

1. `previous = _hotkey`;`_hotkey = null`;`previous?.Dispose()`。
2. `RegisterHotkey(vk, (HotkeyModifiers)modifiers, notify: false)` 失败:
   - `failure = _lastHotkeyError ?? "注册失败。"`;
   - **回滚**:`RegisterHotkey(previous?.VirtualKey ?? HotkeyService.DefaultHotkeyVirtualKey, previous is null ? HotkeyModifiers.None : previous.Modifiers, notify: false)`;
   - 返回 `failure`(UI 显示「快捷键未生效:{error}」,并保留旧值)。
3. 成功:`_settings = _settings with { HotKeyVk = virtualKey, HotKeyModifiers = modifiers, HotKeyEnabled = true }`;`TrySave`;`_viewModel?.Settings.Apply(_settings)`;返回 `null`。

录制流程(UI 侧,`SettingsView` + `SettingsViewModel`):

- 「录制」按钮 → `BeginHotkeyCapture()`(`WaitingForHotkey = true`,提示文案 `请按键…(Esc 取消)`)并 `Keyboard.Focus(view)`。
- `PreviewKeyDown`(仅当 `WaitingForHotkey`):
  - `Esc` → `CancelHotkeyCapture()`(状态 `已取消快捷键录制。`),handled;
  - 纯修饰键(`LeftCtrl/RightCtrl/LeftAlt/RightAlt/LeftShift/RightShift/LWin/RWin/System`)→ 忽略,继续等;
  - `vk = KeyInterop.VirtualKeyFromKey(e.Key)`;`vk is <= 0 or > 0xFE` → 忽略;
  - `ApplyHotkey(vk, CurrentModifiers())`,handled。
- `CurrentModifiers()`:`Alt→0x01`、`Control→0x02`、`Shift→0x04`、`Windows→0x08` 按位或。
- `ApplyHotkey`:清 `WaitingForHotkey`;`error = host.TrySetHotkey(...)`;成功 → 状态 `快捷键已改为 {HotkeyName}。` 并刷新 `HotkeyText/HotkeyPrompt`;失败 → `快捷键未生效:{error}`。
- 关闭启用开关时走 `ApplySettings`(`HotKeyEnabled=false` → 释放并置空 `_hotkey`)。

### 7.5 热键动作 [MUST]

`ToggleModeFromHotkey()`(在消息窗口线程 = UI 线程):

1. `next = _settings.Mode == GMode ? Balanced : GMode`(**只在这两态间对跳**;处于 `Custom` 时按 G)。
2. `ApplyMode(next)`。
3. `Notify("已切换模式", $"{UiText.ModeLabel(next)} · CPU {CpuC ?? "--"} ℃ / GPU {GpuC ?? "--"} ℃")`(**无论模式是否真的切换成功都会发通知**,因为 `ApplyMode` 无返回值)。

---

## 8. 开机自启(计划任务)

### 8.1 常量 [MUST]

| 名称 | 值 |
|---|---|
| `TaskName` | `TCC-G15-Modern` |
| `Description` | `TCC-G15 Modern autostart (github.com/AlexIII/tcc-g15, GPLv3)` |
| `DefaultArguments` | `--autostart --minimized` |
| 旧版任务名 | `TCC_G15` |

### 8.2 XML 生成(`BuildTaskXml(exePath, arguments = DefaultArguments)`)[MUST]

- 空/空白 `exePath` → `ArgumentException("exe path is empty", "exePath")`。
- 不以 `.exe` 结尾(忽略大小写)→ `ArgumentException("autorun requires a .exe path (PyInstaller 脚本路径无法直接注册)", "exePath")`。
- `exePath`、`arguments` 都做 `SecurityElement.Escape`;模板中的 `Command` 额外包一层双引号。
- 输出(**UTF-16 声明,实际文件编码为 `Encoding.Unicode`**):

```xml
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{escaped Description}</Description>
    <URI>\TCC-G15-Modern</URI>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>true</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{escaped exePath}"</Command>
      <Arguments>{escaped arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
```

要点:登录触发(`LogonTrigger`)、`InteractiveToken`(当前用户交互式登录令牌)、`HighestAvailable`(能提权则提权,通常**不弹 UAC**)、`IgnoreNew`(与单实例互为双保险)、`ExecutionTimeLimit=PT0S`(**永不超时终止**)、`StartWhenAvailable`、`PT0S` + `Priority 7`。

### 8.3 命令与流程 [MUST]

`WriteTaskXml(exePath, arguments = DefaultArguments, directory = null)`:

- 目录默认 `Path.GetTempPath()`;`CreateDirectory`;
- 文件 `tcc-g15-task-{Environment.ProcessId}.xml`;
- `File.WriteAllText(path, xml, Encoding.Unicode)`;返回路径。

`TryCreate(exePath, out output)`:

1. `WriteTaskXml` 抛异常 → `output = $"生成任务 XML 失败:{ex.Message}"`,`false`。
2. `RunSchtasks($"/create /xml \"{xmlPath}\" /tn \"{TaskName}\" /f", out output)`。
3. `finally`:`File.Delete(xmlPath)`(`IOException` 吞)。
4. **成功判定只看退出码**,不比对输出(中文系统提示是本地化的,不能等 `SUCCESS`)。

`TryDelete(out output)` → `RunSchtasks($"/delete /tn \"{TaskName}\" /f", out output)`。

`Exists(out output)` → `RunSchtasks($"/query /tn \"{TaskName}\"", out output)`(退出码 0 即存在)。

`RunSchtasks(arguments, out output)`:

- `ProcessStartInfo("schtasks.exe") { UseShellExecute=false, CreateNoWindow=true, RedirectStandardOutput=true, RedirectStandardError=true }`;
- `Process.Start` 为 null → `output = "无法启动 schtasks.exe"`,`false`;
- 先 `StandardOutput.ReadToEnd()` 再 `StandardError.ReadToEnd()`(**按此顺序**),然后 `WaitForExit(15_000)`;
- `output = string.IsNullOrWhiteSpace(stderr) ? stdout : stderr`;`return ExitCode == 0`;
- `Win32Exception|InvalidOperationException` → `output = $"调用 schtasks 失败:{ex.Message}"`,`false`。

### 8.4 宿主侧开关与旧版检测 [MUST]

`TrySetAutostart(enabled, out error)`:

1. `exePath = Environment.ProcessPath`;非 `.exe`(或空)→ `error = "当前进程不是 .exe,无法注册开机自启。"`,`false`。
2. `enabled ? AutostartTask.TryCreate(exePath, out output) : AutostartTask.TryDelete(out output)`。
3. 失败 → `error = output`;`_log.Warn($"自启{(enabled ? "启用" : "禁用")}失败:{output}")`;`false`(UI 回滚开关)。
4. 成功 → `_autostartEnabled = enabled`;`_log.Info($"自启已{(enabled ? "启用" : "禁用")}。")`;`error = null`;`true`。

`WarnAboutLegacyAutostart()`(启动步骤 23):

- 若 `_settings.LegacyTaskNoticed || !LegacyTaskProbe.Exists()` → 返回;
- `_log.Warn("检测到旧版自启任务 TCC_G15,可能与新版重复常驻。")`;
- `Notify("检测到旧版自启任务", "任务计划里还有旧版 TCC_G15。建议在「任务计划程序」中禁用,避免两个程序同时控制风扇。", warning: true)`;
- `_settings = _settings with { LegacyTaskNoticed = true }`;`TrySave`(只提示一次,除非配置文件被删)。

`LegacyTaskProbe.Exists()`:`schtasks.exe /query /tn "TCC_G15"`(`UseShellExecute=false`、`CreateNoWindow`、双路重定向),读空两路输出后 `WaitForExit(10_000)`;**`ExitCode == 0` 即存在**;`Process.Start` 为 null 或 `Win32Exception|InvalidOperationException` → `false`。**只查询,绝不修改用户任务**。

---

## 9. 诊断命令行(`--diagnostics` / `--export-settings`)

### 9.1 `DiagnosticsRunner.Run(args, outputPath)` 顺序 [MUST]

1. `dataDirectory = AppPaths.DataDirectory`;`Directory.CreateDirectory`。
2. `reader = new LegacyQSettingsReader()`(只读 HKCU 探测;候选路径依次
   `Software\github.com\AlexIII\tcc-g15\AWCC`、`Software\github.com/AlexIII/tcc-g15\AWCC`、`Software\AWCC\AWCC`,要求 `ValueCount > 0`)。
3. 通道选择(**重新扫 `args`,不读 `CliOptions`**):
   - `--simulate` 或 `--sim`(大小写不敏感,**不含 `-s`**)→ `new SimulatedAwccChannel()`(默认温度 provider:传感器 1 → 55、6 → 48);
   - 否则 `ComAwccChannel.TryOpen(out channelError)`,失败则 `UnavailableAwccChannel(channelError)`。
4. `HardwareProbe.Run(channel, new ProbeOptions { ScanSensors = true(默认), IsAdministrator = AdminCheck.IsAdministrator(), InParameterNames = 真实通道时 3 个方法的入参名 })`:
   - `InParameterNames` 键序固定:`Thermal_Information`、`GetFanSensors`、`Thermal_Control`,值来自 `GetInParameterNameForDiagnostics`(可能为 null);非真实通道时为 `null`(报告中显示「未采集」)。
5. 组装 Markdown(§9.2),`File.WriteAllText(reportPath, text, UTF8Encoding(false))`,`channel.Dispose()`。
6. `try { Clipboard.SetText(reportPath); } catch { }`(WinExe 无控制台,顺手把路径放到剪贴板)。
7. `Console.WriteLine(reportPath)`(WinExe 通常不可见)。
8. `return 0`。

### 9.2 报告结构与字段/单位 [MUST]

顶层(CLI 版,注意与界面版的标题不同):

```
# TCC-G15 Modern 诊断报告

- 时间:{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz}
- 版本:{typeof(DiagnosticsRunner).Assembly 版本 ToString(3) ?? "0.0.0"}
- 程序:{Environment.ProcessPath}
- 管理员:{AdminCheck.IsAdministrator()}                     ← 布尔,True/False
- 模拟后端:{simulated}                                       ← 布尔
- 通道错误:{(空 ? "无" : channelError)}
- 通道最后错误:{(空 ? "无" : comChannel?.LastError)}
- 旧版 QSettings:{(HasLegacyData ? reader.ResolvedPath : "未检测到")}

{report.ToMarkdown()}
```

`ProbeReport.ToMarkdown()` 自带段落(顺序固定):

```
## TCC-G15 硬件自检报告

- 时间:{At:yyyy-MM-dd HH:mm:ss zzz}
- 管理员权限:{是 | **否**(硬件访问会被拒绝)}
- WMI 通道:{已打开 | **打开失败**}
- 错误:{Error}                       ← 仅当非空输出
- 读取 / 写入 / 失败:{Reads} / {Writes} / {Failures}
- USTT 平衡补丁(160):{未探测(只读模式不会写) | 可用 | 不可用,退回 151}

### 方法入参名(用于 C# COM 调用)

| 方法 | 入参名 |
|---|---|
| `{method}` | {`{name}` | 未发现(将尝试 arg2/arg/Arg0)} |
（无数据时：| — | 未采集 |）

### 往返延迟

| 调用 | 中位延迟 |
|---|---|
| `{call}` | {ms:0.00} ms |
（无数据时：| — | 未采集 |）

### 风扇({N} 个)

（无风扇：> 没有发现任何风扇。请确认是否以管理员身份运行,以及机型是否支持。）
| # | fanId | 角色 | 依据 | 关联传感器 | 首个传感器温度 |
|---|---|---|---|---|---|
| {Index+1} | {FanId}(0x{FanId:X2}) | {Role} | {RoleSource} | [{SensorIds}] | {t ℃ | —} |

### 传感器扫描(1–48)

- 有读数:{valid}/{total}

| sensorId | 温度 |
|---|---|
| {id} | {t} ℃ |
```

数据来源细节:

- 风扇:仅在通道已打开时 `FanDiscovery.Discover(device)`(与宿主启动的扫描同一算法)。
- 传感器扫描:`for (id = AwccIds.SensorFirst(1); id <= SensorLast(0x30=48); id++)` 逐个 `device.ReadTemperature(id)`;只有 `TempC.HasValue` 的进入表格。
- 往返延迟(`MeasureLatency`,**只读,绝不写 Thermal_Control**):
  - 迭代次数 5,取**中位数**(排序后 `values[Count/2]`,偶数个取上中位);
  - 传感器:扫描结果里第一个有读数的 sensorId,否则 `KnownCpuSensor = 1`;
  - `result[$"Thermal_Information(sensor {id})"]` = 中位毫秒;
  - 若有风扇:`result[$"GetFanSensors(fan {fans[0].FanId})"]` = 中位毫秒。
- 首个传感器温度:取该风扇 `PrimarySensorId`(= `SensorIds[0]`)在扫描结果中的读数,找不到 → `—`。
- `DeviceStats` 来自探针自己的 `AwccDevice`(因此只统计探针的调用,不会出现「读取 0」这种自相矛盾的数据)。

### 9.3 报告路径解析 `ResolveReportPath(outputPath, dataDirectory)` [MUST]

- 文件名:`diagnostics-{DateTime.Now:yyyyMMdd-HHmmss}.md`(**本地时间**)。
- `outputPath` 空白 → `CreateDirectory(dataDirectory)`;返回 `<data>\<fileName>`。
- `full = Path.GetFullPath(outputPath)`;
  - 以 `.md` 结尾(忽略大小写)→ 视为完整文件路径,`CreateDirectory(父目录)`(非空时),返回 `full`(同名覆盖);
  - 否则视为目录 → `CreateDirectory(full)`;返回 `<full>\<fileName>`。
- 编码:`UTF8Encoding(false)`。

### 9.4 `--export-settings` 独立路径(`DiagnosticsRunner.ExportSettings(path)`)[MUST]

1. `store = new JsonSettingsStore(AppPaths.SettingsPath)`;`settings = store.Load()`(会走归一化;读不到即默认值);
2. `store.SaveTo(path, settings)`(原子写);
3. 成功 → `Console.WriteLine($"已导出:{path}")`;`return 0`;
4. `IOException|UnauthorizedAccessException` → `Console.Error.WriteLine("导出失败:" + ex.Message)`;`return 1`。

[NOTE] 与 `HostRuntime.ExportSettings`(界面路径,写的是**内存中的当前配置**)不同:CLI 版**从磁盘重读**,因此不包含尚未保存的改动。

---

## 10. 异常/日志文案、性能计数

### 10.1 日志级别与来源

- `RollingLog.MinimumLevel = Info`;因此 `Debug` 从未落盘。
- 前缀约定:`配置:`(加载/归一化)、`界面异常 #{n}:`(UI 线程)、`采样异常(第 {n} 次):`、`热键注册失败:`、`自启…失败:`、`退出清理异常:` 等。

启动/退出关键行(顺序即日志顺序):

```
=== TCC-G15 Modern 启动 (pid {pid}, admin={bool}, autostart={bool}, elevated={bool}, simulate={bool}, safe-mode={bool}) ===
程序路径:{ProcessPath}
数据目录:{dir}[ (首选目录不可写,已回退)]
配置:{field} - {message}                        ← 每条加载 issue
已从旧版 QSettings 迁移 {n} 个字段。 / 检测到旧版 QSettings({path}),但没有可迁移的字段。
已导入配置:{path} / 导入配置失败:{error}
[启动打点] 配置 {ms} ms
检测到上次未正常退出(标记模式 {legacy}),恢复 Balanced。
模式写入 {legacy}:{成功|失败},USTT(160)={可用|不可用(回退 151)|未探测}
安全模式:不写任何硬件(模式/占空比)。
[启动打点] 硬件 {ms} ms
GPU 温度源:NVML({name}) | GPU 温度源:AWCC({error})
风扇拓扑缓存命中({n} 个):{path} / 风扇扫描完成,已缓存 {n} 个风扇:{path} / 没有发现风扇(驱动缺失或非 Dell 机器)。/ 发现 fan{id}={Role}({RoleSource}), ...
设备:{device ?? 未知} / BIOS {bios ?? 未知} / CPU {cpu ?? 未知} / GPU {gpu ?? 未知(仅 AWCC)}
[启动打点] 窗口 {ms} ms
[启动打点] 托盘 {ms} ms
热键已注册:{mods}+0x{VK:X2}。
采样线程已启动,周期 {ms} ms。
启动完成:{ms} ms(风扇 {n} 个,采样 {ms} ms)
检测到旧版自启任务 TCC_G15,可能与新版重复常驻。
正在退出…
=== 退出完成(运行 {hh:mm:ss}) ===
```

### 10.2 全部用户可见异常/警告文案(中文逐字)

| 场景 | 文案 |
|---|---|
| 致命启动异常 | `TCC-G15 启动失败:{msg}\n\n详细信息:%TEMP%\tccg15-fatal.log` |
| 运行时启动失败 | `启动失败:{msg}\n\n详细日志:{logDir}\app.log` |
| 界面异常(首次) | `界面出现异常,程序会继续运行。后续同类异常只写入日志。\n\n{msg}` |
| 已有实例 | `TCC-G15 已经在运行(托盘区)。` |
| 参数错误 | `{error}\n\n{Usage}` |
| 未知参数 | `未知参数:{arg}` |
| 缺少取值 | `--diagnostics-out 需要一个路径参数。` / `--export-settings 需要一个路径参数。` / `--import-settings 需要一个路径参数。` |
| 提权失败(非 exe) | `当前进程不是 .exe,无法提权重启。` |
| 自启失败(非 exe) | `当前进程不是 .exe,无法注册开机自启。` |
| 自启 XML 生成失败 | `生成任务 XML 失败:{msg}` |
| schtasks 启动失败 | `无法启动 schtasks.exe` |
| schtasks 调用异常 | `调用 schtasks 失败:{msg}` |
| 热键 VK 非法 | `热键码 0x{VK:X2} 非法(应为 0x01..0xFE)。` |
| 热键被占用 | `该组合已被其它程序占用(错误 1409)。` |
| 热键参数无效 | `热键无效(错误 1400)。` |
| 热键注册其它失败 | `RegisterHotKey 失败(错误 {code})。` |
| 热键已注册 | `热键已注册。` |
| 热键注册(后端未给原因) | `注册热键 {mods}0x{VK:X2} 失败(通常是被其它程序占用)。` |
| 安全模式拒绝切模式 | `当前处于安全模式(只读),无法切换到自定义模式。` |
| 驱动拒绝切换(结果串) | `曲线已保存,但驱动拒绝切到自定义模式。可稍后重试,或先改用均衡/G 模式。` |
| 关闭确认框 | `关闭窗口时最小化到托盘(后台继续监控温度)?\n\n选「否」则关闭窗口即退出程序。` |
| 导出历史写盘失败 | `写文件失败:{msg}` |
| 导出配置失败 | `导出失败:{msg}` |
| 导入配置失败 | `读取配置失败:{msg}` / `文件不存在:{path}` / `文件内容为空或不是合法配置。` |
| 曲线节点过少(归一化) | `曲线少于 2 个节点,已回退预设曲线。` |

### 10.3 性能计数(`--perf`)[MUST]

`LogPerf(uiStarted)`(在 `UpdateUi` 内、`ApplySnapshot` 之后):

1. `!_cli.Perf` → 返回;
2. `now = Stopwatch.GetTimestamp()`;`Stopwatch.GetElapsedTime(_perfLastLog, now).TotalSeconds < 10` → 返回(**限流 10 s**);
3. `_perfLastLog = now`;
4. `uiMs = Stopwatch.GetElapsedTime(uiStarted, now).TotalMilliseconds`;
5. `using var process = Process.GetCurrentProcess()`;
6. `glassAvg = GlassBackdrop.SnapshotCount > 0 ? TotalSnapshotMilliseconds / SnapshotCount : 0`;
7. 单行日志:

```
[perf] ui={uiMs:0.0}ms glassLast={GlassBackdrop.LastSnapshotMilliseconds:0.0}ms glassN={SnapshotCount} glassAvg={glassAvg:0.0}ms hist={_pendingHistory.Count} pts ws={WorkingSet64/1048576}MB gc0={GC.CollectionCount(0)} gc1={...} gc2={...} cpu={process.TotalProcessorTime.TotalSeconds:0.0}s
```

字段:UI 线程一次刷新的耗时(ms)、最近/次数/平均玻璃快照耗时、本次拷贝的历史点数、进程工作集(MB,整数)、三代 GC 计数、进程累计 CPU 秒。
[NOTE] 数值全部走默认 culture(非 Invariant);`_perfLastLog` 初值 = 构造时的 `Stopwatch.GetTimestamp()`,故第一条约在启动后 10 s 内不出现。

---

## 11. 常量与不变量速查

| 常量 | 值 |
|---|---|
| 单实例互斥体 | `Local\TccG15Modern.Instance` |
| 热键 id | `1` |
| 默认热键 | VK `0x80`(F17),modifiers `0`,enabled `true` |
| 默认采样周期 | 1000 ms(允许 500..5000) |
| 看门狗 | `period × 3`(factor 下限 2);未心跳即 `stalled` |
| 采样线程 | 后台、`AboveNormal`、名 `TccG15.SamplingLoop`、`Join` 超时 2 s |
| 采样打点 tick | `3`、`10`、`20`(各一行日志) |
| 历史拷贝量 | 概览/其它页 `360`;History 页 `max(360, RequiredSamples)`;RequiredSamples = 320 / 1900 / 7300;CSV 导出固定 7300 |
| 历史容量 | `7200` 点 |
| 风扇写限流 | 最小间隔 200 ms、死区 3 |
| 日志 | `app.log`,2 MiB 轮转,保留 `app.1.log`/`app.2.log`,`Info` 起 |
| tooltip 上限 | 120 字符 |
| 气泡时长 | 4000 ms |
| flyout 重开抑制 | 150 ms;锚点偏移 8;工作区边距 8;初始位置 (-20000, -20000);宽度 320 |
| 采样错误日志 | 前 5 条逐条,之后 60 s 一条 |
| 连续错误告警 | `>= 3` 时 Warn 一次;恢复时 Info 一次 |
| 自启任务 | `TCC-G15-Modern`,参数 `--autostart --minimized`,登录触发,`InteractiveToken` + `HighestAvailable`,`ExecutionTimeLimit=PT0S`;旧版 `TCC_G15` |
| 图标尺寸 | `SmallIconSize.Width` 夹到 12..64;`>= 20` 才画数字 |
| 失败保护默认 | CPU 95 ℃ / GPU 85 ℃、触发 8 s、复位 60 s、预警余量 3 ℃、传感器连败 3 次 |

复刻不变量(实现时必须成立):

1. **UI 线程永不因等采样而阻塞**:seqlock 读最多 8 次自旋,退化返回上一份快照。
2. **采样线程永不因异常退出**:`Tick` 异常、`onSnapshot`/`onError` 异常全部吞掉并计数。
3. **任何硬件写都受 `--safe-mode` 拦截**:`RestoreDirtyState`、`TryApplyMode`、`ApplyCustomCurve`、`Shutdown` 四处。
4. **退出必须尝试把模式恢复成 Balanced**(安全模式除外),并清除 `session.marker`。
5. **配置/日志/标记写失败不得阻止程序启动**(各层 catch → 默认值/降级)。
6. **每个用户可见通知都来自托盘气泡**;托盘未建立时 `Notify` 静默丢弃。
7. **窗口关闭 ≠ 退出**:由 `MinimizeOnClose`(首次弹框询问,`Cancel` 视为「是」)与 `_allowExit` 决定。
8. **重复 `Shutdown()` 安全**:`_disposed` 先置位,`_log.Dispose()` 之后的日志全部无效。
