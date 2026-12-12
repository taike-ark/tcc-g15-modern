namespace TccG15.AppHost;

/// <summary>
/// 命令行开关(与 docs/04 F9 对齐)。旧版只认 <c>--minimized</c>,这里保持兼容并补齐排查入口。
/// </summary>
internal sealed class CliOptions
{
    public bool Minimized { get; private init; }

    /// <summary>由自启任务拉起(用于权限日志/行为区分)。</summary>
    public bool Autostart { get; private init; }

    /// <summary>已经通过 runas 提权过的实例,防止再套娃。</summary>
    public bool Elevated { get; private init; }

    /// <summary>明确要求只读启动,不尝试自动提权。</summary>
    public bool NoElevate { get; private init; }

    /// <summary>忽略风扇拓扑缓存,强制重新扫描。</summary>
    public bool RescanFans { get; private init; }

    /// <summary>每 10 秒输出一次性能计数(--perf),默认关。</summary>
    public bool Perf { get; private init; }

    public bool Simulate { get; private init; }

    /// <summary>安全模式:只读,不写模式/占空比(排查「是不是软件把风扇搞坏了」)。</summary>
    public bool SafeMode { get; private init; }

    public bool Diagnostics { get; private init; }

    /// <summary>诊断报告输出位置(文件或目录);<c>null</c> = 数据目录。</summary>
    public string? DiagnosticsOutput { get; private init; }

    public string? ExportSettingsPath { get; private init; }

    public string? ImportSettingsPath { get; private init; }

    public string? Error { get; private init; }

    public bool ShowHelp { get; private init; }

    public const string Usage = """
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
        """;

    public static CliOptions Parse(string[] args)
    {
        bool minimized = false;
        bool autostart = false;
        bool elevated = false;
        bool noElevate = false;
        bool rescanFans = false;
        bool perf = false;
        bool simulate = false;
        bool safeMode = false;
        bool diagnostics = false;
        bool help = false;
        string? diagnosticsOut = null;
        string? export = null;
        string? import = null;
        string? error = null;

        for (int i = 0; i < args.Length; i++)
        {
            string arg = args[i];
            switch (arg.ToLowerInvariant())
            {
                case "--minimized":
                case "-m":
                    minimized = true;
                    break;
                case "--autostart":
                    autostart = true;
                    break;
                case "--no-elevate":
                    noElevate = true;
                    break;
                case "--elevated":
                    elevated = true;
                    break;
                case "--rescan-fans":
                    rescanFans = true;
                    break;
                case "--perf":
                    perf = true;
                    break;
                case "--simulate":
                case "--sim":
                case "-s":
                    simulate = true;
                    break;
                case "--safe-mode":
                    safeMode = true;
                    break;
                case "--diagnostics":
                    diagnostics = true;
                    break;
                case "--diagnostics-out":
                    if (i + 1 >= args.Length)
                    {
                        error ??= "--diagnostics-out 需要一个路径参数。";
                        break;
                    }

                    diagnosticsOut = args[++i];
                    break;
                case "--export-settings":
                    if (i + 1 >= args.Length)
                    {
                        error ??= "--export-settings 需要一个路径参数。";
                        break;
                    }

                    export = args[++i];
                    break;
                case "--import-settings":
                    if (i + 1 >= args.Length)
                    {
                        error ??= "--import-settings 需要一个路径参数。";
                        break;
                    }

                    import = args[++i];
                    break;
                case "--help":
                case "-h":
                case "/?":
                    help = true;
                    break;
                default:
                    error ??= $"未知参数:{arg}";
                    break;
            }
        }

        return new CliOptions
        {
            Minimized = minimized,
            Autostart = autostart,
            Elevated = elevated,
            NoElevate = noElevate,
            RescanFans = rescanFans,
            Perf = perf,
            Simulate = simulate,
            SafeMode = safeMode,
            Diagnostics = diagnostics,
            DiagnosticsOutput = diagnosticsOut,
            ExportSettingsPath = export,
            ImportSettingsPath = import,
            ShowHelp = help,
            Error = error,
        };
    }
}
