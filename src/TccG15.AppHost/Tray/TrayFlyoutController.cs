using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using TccG15.Ui.Tray;
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;
using Forms = System.Windows.Forms;

namespace TccG15.AppHost.Tray;

/// <summary>
/// 托盘弹出层的定位/生命周期控制器：
/// 右键锚点 → 工作区翻转/钳制 → 显示/激活 → 失焦或 Esc 关闭。
/// </summary>
internal sealed class TrayFlyoutController : IDisposable
{
    private const int ReopenSuppressMs = 150;

    private readonly ITrayFlyoutHost _host;
    private readonly Dispatcher _dispatcher;
    private TrayFlyoutWindow? _window;
    private long _lastClosedTicks;

    public TrayFlyoutController(ITrayFlyoutHost host, Dispatcher dispatcher)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _dispatcher = dispatcher ?? throw new ArgumentNullException(nameof(dispatcher));
    }

    public void Show()
    {
        if (!_dispatcher.CheckAccess())
        {
            _dispatcher.BeginInvoke(new Action(Show));
            return;
        }

        if (_window is { IsVisible: true })
        {
            _window.Close();
            return;
        }

        if (Environment.TickCount64 - _lastClosedTicks < ReopenSuppressMs)
        {
            return;
        }

        var viewModel = new TrayMenuViewModel(_host);
        viewModel.Apply(_host.GetStatus());

        var window = new TrayFlyoutWindow
        {
            DataContext = viewModel,
            Left = -20000,
            Top = -20000,
        };
        window.Closed += OnWindowClosed;

        try
        {
            window.Show();
            window.UpdateLayout();
            Position(window);
            window.Activate();
            window.FocusFirst();
            window.Deactivated += (_, _) =>
            {
                try
                {
                    window.Close();
                }
                catch (InvalidOperationException)
                {
                    // 关闭/退出过程中会再次收到 Deactivated;忽略重复 Close。
                }
            };
            _window = window;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            // 应用正在退出/窗口已不可显示:不要因为托盘菜单把进程带走。
            try
            {
                window.Close();
            }
            catch (InvalidOperationException)
            {
            }
        }
    }

    private void Position(TrayFlyoutWindow window)
    {
        System.Drawing.Point anchor = Forms.Cursor.Position;
        Forms.Screen screen = Forms.Screen.FromPoint(anchor);
        DpiScale dpi = VisualTreeHelper.GetDpi(window);
        double scaleX = dpi.DpiScaleX <= 0 ? 1 : dpi.DpiScaleX;
        double scaleY = dpi.DpiScaleY <= 0 ? 1 : dpi.DpiScaleY;

        double width = window.ActualWidth;
        double height = window.ActualHeight;
        double left = anchor.X / scaleX;
        double top = (anchor.Y / scaleY) + 8;

        double areaLeft = (screen.WorkingArea.Left / scaleX) + 8;
        double areaTop = (screen.WorkingArea.Top / scaleY) + 8;
        double areaRight = (screen.WorkingArea.Right / scaleX) - 8;
        double areaBottom = (screen.WorkingArea.Bottom / scaleY) - 8;

        if (top + height > areaBottom)
        {
            top = (anchor.Y / scaleY) - height - 8;
        }

        left = Math.Clamp(left, areaLeft, Math.Max(areaLeft, areaRight - width));
        top = Math.Clamp(top, areaTop, Math.Max(areaTop, areaBottom - height));

        window.Left = left;
        window.Top = top;
    }

    private void OnWindowClosed(object? sender, EventArgs e)
    {
        if (sender is TrayFlyoutWindow window)
        {
            window.Closed -= OnWindowClosed;
        }

        _window = null;
        _lastClosedTicks = Environment.TickCount64;
    }

    public void Dispose()
    {
        TrayFlyoutWindow? window = _window;
        _window = null;
        if (window is not null)
        {
            window.Closed -= OnWindowClosed;
            try
            {
                window.Close();
            }
            catch (InvalidOperationException)
            {
            }
        }
    }
}
