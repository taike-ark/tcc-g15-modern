using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Windows;
using System.Windows.Threading;
using TccG15.App.Diagnostics;
using TccG15.App.Hotkeys;
using TccG15.App.Lifecycle;
using TccG15.App.Sampling;
using TccG15.App.Devices;
using TccG15.App.Settings;
using TccG15.App.Startup;
using TccG15.AppHost.Hotkeys;
using TccG15.AppHost.Tray;
using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.History;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Session;
using TccG15.Core.Settings;
using TccG15.Core.Time;
using TccG15.Hardware;
using TccG15.Hardware.Nvml;
using TccG15.Ui;
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;

namespace TccG15.AppHost;

internal sealed partial class HostRuntime
{
    private bool? AskMinimizePreference()
    {
        MessageBoxResult result = MessageBox.Show(
            "关闭窗口时最小化到托盘(后台继续监控温度)?\n\n选「否」则关闭窗口即退出程序。",
            "TCC-G15",
            MessageBoxButton.YesNoCancel,
            MessageBoxImage.Question);

        return result switch
        {
            MessageBoxResult.Yes => true,
            MessageBoxResult.No => false,
            _ => true,
        };
    }


    private void SaveWindowGeometry()
    {
        if (_shell is null)
        {
            return;
        }

        (double left, double top, double width, double height) = _shell.CurrentBounds;
        _settings = _settings with
        {
            WindowX = (int)Math.Round(left),
            WindowY = (int)Math.Round(top),
            WindowWidth = (int)Math.Round(width),
            WindowHeight = (int)Math.Round(height),
        };
        TrySave(_settings);
    }


    private void RequestExit()
    {
        _allowExit = true;
        _shell?.AllowClose();
        _dispatcher.BeginInvoke(DispatcherPriority.Normal, new Action(() =>
        {
            _shell?.Close();
            Shutdown();
        }));
    }


    public void ShowWindow(string page)
    {
        if (_shell is null)
        {
            return;
        }

        if (_viewModel is not null && Enum.TryParse(page, ignoreCase: true, out AppPage parsed))
        {
            _viewModel.CurrentPageKey = parsed;
        }

        _shell.Show();
        _shell.WindowState = _shell.WindowState == WindowState.Minimized ? WindowState.Normal : _shell.WindowState;
        _shell.Activate();
        _shell.Topmost = true;
        _shell.Topmost = false;
        _shell.Focus();
    }


    private void ToggleWindow()
    {
        if (_shell is null)
        {
            return;
        }

        if (_shell.IsVisible && _shell.WindowState != WindowState.Minimized)
        {
            _shell.Hide();
        }
        else
        {
            ShowWindow(_viewModel?.CurrentPageKey.ToString() ?? "Overview");
        }
    }


    public bool RequestClose()
    {
        if (_allowExit)
        {
            return true;
        }

        bool? preference = _settings.MinimizeOnClose;
        if (preference is null)
        {
            preference = AskMinimizePreference();
            _settings = _settings with { MinimizeOnClose = preference };
            TrySave(_settings);
        }

        if (preference == true)
        {
            _dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
            {
                SaveWindowGeometry();
                _shell?.Hide();
                _tray?.ShowBalloon("TCC-G15 仍在运行", "采样与失效保护继续在后台工作;从托盘图标可以重新打开。");
            }));
            return false;
        }

        return true;
    }


}
