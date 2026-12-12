using System.Drawing;
using System.Runtime.InteropServices;
using TccG15.Core.Protocol;
using Forms = System.Windows.Forms;

namespace TccG15.AppHost.Tray;

/// <summary>
/// 托盘驻留:图标(温度徽标)、悬停提示、右键请求。
/// 自绘菜单由 <see cref="TrayFlyoutController"/> 承担;
/// 本类只保留 in-box <see cref="Forms.NotifyIcon"/> 承载图标与气泡。
/// </summary>
internal sealed class TrayService : IDisposable
{
    private readonly Forms.NotifyIcon _notifyIcon;
    private readonly bool _simulate;

    private IntPtr _iconHandle = IntPtr.Zero;
    private int? _renderedTemperature = int.MinValue;
    private ThermalMode _renderedMode = (ThermalMode)255;
    private bool _renderedLight;
    private string? _lastTooltip;

    public TrayService(bool lightTaskbar, bool simulate)
    {
        _renderedLight = lightTaskbar;
        _simulate = simulate;

        _notifyIcon = new Forms.NotifyIcon
        {
            Visible = true,
            Text = "TCC-G15",
        };
        _notifyIcon.MouseClick += OnMouseClick;
        _notifyIcon.MouseDoubleClick += OnMouseDoubleClick;

        UpdateIcon(null, ThermalMode.Balanced);
    }

    public event EventHandler? ShowRequested;

    public event EventHandler? ToggleWindowRequested;

    public event EventHandler? CycleModeRequested;

    /// <summary>右键(或托盘菜单键):由宿主弹出 WPF 自绘菜单。</summary>
    public event EventHandler? MenuRequested;

    /// <summary>每次采样后调用:只更新 tooltip 与图标,不再维护原生菜单。</summary>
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
        string tooltip = cpuTemp is int c && gpuTemp is int g
            ? $"CPU {c} ℃ · {FormatRpm(cpuRpm)}\nGPU {g} ℃ · {FormatRpm(gpuRpm)}\n" +
              $"模式:{ModeLabel(mode)}{(string.IsNullOrEmpty(curveName) ? string.Empty : $"(曲线:{curveName})")}" +
              (_simulate ? "\n[模拟后端]" : string.Empty)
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

        int? digit = cpuTemp;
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
        else if (e.Button == Forms.MouseButtons.Right)
        {
            MenuRequested?.Invoke(this, EventArgs.Empty);
        }
    }

    private void OnMouseDoubleClick(object? sender, Forms.MouseEventArgs e)
    {
        if (e.Button == Forms.MouseButtons.Left)
        {
            ShowRequested?.Invoke(this, EventArgs.Empty);
        }
    }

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
        _renderedTemperature = temperature;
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

        if (_iconHandle != IntPtr.Zero)
        {
            DestroyIcon(_iconHandle);
            _iconHandle = IntPtr.Zero;
        }
    }
}
