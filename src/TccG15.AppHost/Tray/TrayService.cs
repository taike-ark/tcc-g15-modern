using System.Drawing;
using System.Runtime.InteropServices;
using TccG15.Core.Protocol;
using Forms = System.Windows.Forms;

namespace TccG15.AppHost.Tray;

/// <summary>
/// 托盘驻留:图标(温度徽标)、悬停三行、状态化菜单。
/// 用 in-box 的 <see cref="Forms.NotifyIcon"/>(零 NuGet)承载图标与气泡;
/// 菜单用 <see cref="Forms.ContextMenuStrip"/> 以拿到系统一致的高 DPI 行为。
/// </summary>
internal sealed class TrayService : IDisposable
{
    private readonly Forms.NotifyIcon _notifyIcon;
    private readonly Forms.ContextMenuStrip _menu;
    private readonly Forms.ToolStripMenuItem _statusItem;
    private readonly Forms.ToolStripMenuItem _cpuItem;
    private readonly Forms.ToolStripMenuItem _gpuItem;
    private readonly Forms.ToolStripMenuItem _customItem;
    private readonly Forms.ToolStripMenuItem _balancedItem;
    private readonly Forms.ToolStripMenuItem _gModeItem;
    private readonly Forms.ToolStripMenuItem _autostartItem;
    private readonly Forms.ToolStripMenuItem _simulateItem;

    private IntPtr _iconHandle = IntPtr.Zero;
    private int _renderedTemperature = int.MinValue;
    private ThermalMode _renderedMode = (ThermalMode)255;
    private bool _renderedLight;
    private string? _lastCpuText;
    private string? _lastGpuText;
    private string? _lastStatusText;
    private string? _lastTooltip;
    private ThermalMode _lastMenuMode = (ThermalMode)255;

    public TrayService(bool lightTaskbar, bool simulate)
    {
        _renderedLight = lightTaskbar;

        _statusItem = new Forms.ToolStripMenuItem("等待采样…") { Enabled = false };
        _cpuItem = new Forms.ToolStripMenuItem("CPU --") { Enabled = false };
        _gpuItem = new Forms.ToolStripMenuItem("GPU --") { Enabled = false };

        _customItem = new Forms.ToolStripMenuItem("自定义") { Checked = false };
        _balancedItem = new Forms.ToolStripMenuItem("均衡") { Checked = false };
        _gModeItem = new Forms.ToolStripMenuItem("G 模式") { Checked = false };
        _customItem.Click += (_, _) => ModeRequested?.Invoke(this, ThermalMode.Custom);
        _balancedItem.Click += (_, _) => ModeRequested?.Invoke(this, ThermalMode.Balanced);
        _gModeItem.Click += (_, _) => ModeRequested?.Invoke(this, ThermalMode.GMode);

        var showItem = new Forms.ToolStripMenuItem("显示窗口");
        showItem.Click += (_, _) => ShowRequested?.Invoke(this, EventArgs.Empty);
        var curveItem = new Forms.ToolStripMenuItem("风扇曲线");
        curveItem.Click += (_, _) => PageRequested?.Invoke(this, "Curve");
        var historyItem = new Forms.ToolStripMenuItem("温度历史");
        historyItem.Click += (_, _) => PageRequested?.Invoke(this, "History");

        _autostartItem = new Forms.ToolStripMenuItem("开机自启") { CheckOnClick = false };
        _autostartItem.Click += (_, _) => AutostartRequested?.Invoke(this, !_autostartItem.Checked);

        _simulateItem = new Forms.ToolStripMenuItem("模拟后端") { Enabled = false, Visible = simulate };

        var exitItem = new Forms.ToolStripMenuItem("退出");
        exitItem.Click += (_, _) => ExitRequested?.Invoke(this, EventArgs.Empty);

        _menu = new Forms.ContextMenuStrip();
        _menu.Items.AddRange(new Forms.ToolStripItem[]
        {
            _statusItem,
            _cpuItem,
            _gpuItem,
            new Forms.ToolStripSeparator(),
            _customItem,
            _balancedItem,
            _gModeItem,
            new Forms.ToolStripSeparator(),
            showItem,
            curveItem,
            historyItem,
            new Forms.ToolStripSeparator(),
            _autostartItem,
            _simulateItem,
            exitItem,
        });
        _menu.Opening += (_, _) => MenuOpened?.Invoke(this, EventArgs.Empty);

        _notifyIcon = new Forms.NotifyIcon
        {
            Visible = true,
            ContextMenuStrip = _menu,
            Text = "TCC-G15",
        };
        _notifyIcon.MouseClick += OnMouseClick;
        _notifyIcon.MouseDoubleClick += OnMouseDoubleClick;

        UpdateIcon(null, ThermalMode.Balanced);
    }

    public event EventHandler? ShowRequested;

    public event EventHandler? ToggleWindowRequested;

    public event EventHandler? ExitRequested;

    public event EventHandler<ThermalMode>? ModeRequested;

    public event EventHandler<string>? PageRequested;

    public event EventHandler<bool>? AutostartRequested;

    public event EventHandler? MenuOpened;

    public void SetAutostart(bool enabled) => _autostartItem.Checked = enabled;

    public void SetModeChecks(ThermalMode mode)
    {
        _customItem.Checked = mode == ThermalMode.Custom;
        _balancedItem.Checked = mode == ThermalMode.Balanced;
        _gModeItem.Checked = mode == ThermalMode.GMode;
    }

    /// <summary>每次采样后调用:只在「温度数字/模式/任务栏明暗」变化时才重画图标。</summary>
    public void Update(
        int? cpuTemp,
        int? gpuTemp,
        int? cpuRpm,
        int? gpuRpm,
        ThermalMode mode,
        string? curveName,
        bool lightTaskbar,
        string? deviceHealth)
    {
        string cpuText = cpuTemp is int cpu
            ? $"CPU {cpu} ℃ · {FormatRpm(cpuRpm)}"
            : "CPU -- ℃";
        string gpuText = gpuTemp is int gpu
            ? $"GPU {gpu} ℃ · {FormatRpm(gpuRpm)}"
            : "GPU -- ℃";
        string statusText = cpuTemp is not null && gpuTemp is not null
            ? $"{(deviceHealth ?? "状态未知")} · {ModeLabel(mode)}"
            : deviceHealth ?? "读不到温度(驱动/权限?)";

        // WinForms 属性赋值会触发布局:文本不变就不要重复写。
        if (cpuText != _lastCpuText) { _cpuItem.Text = cpuText; _lastCpuText = cpuText; }
        if (gpuText != _lastGpuText) { _gpuItem.Text = gpuText; _lastGpuText = gpuText; }
        if (statusText != _lastStatusText) { _statusItem.Text = statusText; _lastStatusText = statusText; }
        if (mode != _lastMenuMode)
        {
            SetModeChecks(mode);
            _lastMenuMode = mode;
        }

        string tooltip = cpuTemp is int c && gpuTemp is int g
            ? $"CPU {c} ℃ · {FormatRpm(cpuRpm)}\nGPU {g} ℃ · {FormatRpm(gpuRpm)}\n" +
              $"模式:{ModeLabel(mode)}{(string.IsNullOrEmpty(curveName) ? string.Empty : $"(曲线:{curveName})")}"
            : "TCC-G15:读不到温度";

        string trimmed = tooltip.Length > 120 ? tooltip[..120] : tooltip;
        if (trimmed != _lastTooltip)
        {
            _lastTooltip = trimmed;
            try
            {
                _notifyIcon.Text = trimmed;
            }
            catch (ArgumentException)
            {
                // NotifyIcon.Text 对长度敏感;失败就退回短文本,绝不让托盘异常冒到采样线程。
                _notifyIcon.Text = "TCC-G15";
                _lastTooltip = "TCC-G15";
            }
        }

        int digit = cpuTemp ?? 0;
        bool light = lightTaskbar;
        if (digit == _renderedTemperature && mode == _renderedMode && light == _renderedLight)
        {
            return;
        }

        _renderedLight = light;
        UpdateIcon(cpuTemp, mode);
    }

    public void ShowBalloon(string title, string text, bool warning = false)
    {
        try
        {
            _notifyIcon.ShowBalloonTip(
                4000,
                title,
                text,
                warning ? Forms.ToolTipIcon.Warning : Forms.ToolTipIcon.Info);
        }
        catch (InvalidOperationException)
        {
            // 托盘被资源管理器重启等原因导致不可用时忽略:通知不是关键路径。
        }
    }

    private void OnMouseClick(object? sender, Forms.MouseEventArgs e)
    {
        if (e.Button == Forms.MouseButtons.Left)
        {
            ToggleWindowRequested?.Invoke(this, EventArgs.Empty);
        }
        else if (e.Button == Forms.MouseButtons.Middle)
        {
            CycleModeRequested?.Invoke(this, EventArgs.Empty);
        }
    }

    private void OnMouseDoubleClick(object? sender, Forms.MouseEventArgs e)
    {
        if (e.Button == Forms.MouseButtons.Left)
        {
            ShowRequested?.Invoke(this, EventArgs.Empty);
        }
    }

    public event EventHandler? CycleModeRequested;

    private void UpdateIcon(int? temperature, ThermalMode mode)
    {
        int size = Forms.SystemInformation.SmallIconSize.Width;
        using Bitmap bitmap = TrayIconRenderer.Render(size, temperature, mode, _renderedLight);
        IntPtr handle = bitmap.GetHicon();

        Icon icon = Icon.FromHandle(handle);
        _notifyIcon.Icon = icon;

        if (_iconHandle != IntPtr.Zero)
        {
            DestroyIcon(_iconHandle);
        }

        _iconHandle = handle;
        _renderedTemperature = temperature ?? int.MinValue;
        _renderedMode = mode;
    }

    private static string FormatRpm(int? rpm) => rpm is int value ? $"{value:N0} RPM" : "-- RPM";

    private static string ModeLabel(ThermalMode mode) => mode switch
    {
        ThermalMode.Custom => "自定义",
        ThermalMode.GMode => "G 模式",
        ThermalMode.Balanced => "均衡",
        _ => mode.ToString(),
    };

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyIcon(IntPtr handle);

    public void Dispose()
    {
        _notifyIcon.Visible = false;
        _notifyIcon.Dispose();
        _menu.Dispose();

        if (_iconHandle != IntPtr.Zero)
        {
            DestroyIcon(_iconHandle);
            _iconHandle = IntPtr.Zero;
        }
    }
}
