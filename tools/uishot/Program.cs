// 界面快照工具:把 Shell 离屏渲染成 PNG,用于在没有显示器/无法截图的环境里做视觉回归。
// 用法:TccG15.UiShot.exe <输出 png> [dark|light] [overview|history|curve|settings]
using System;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TccG15.Core.Protocol;
using TccG15.Core.Settings;
using TccG15.Ui;
using TccG15.Ui.Tray;
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;

namespace TccG15.UiShot;

public static class Program
{
    [STAThread]
    public static int Main(string[] args)
    {
        string output = args.Length > 0 ? args[0] : "shell.png";
        string themeName = args.Length > 1 ? args[1] : "dark";
        string pageName = args.Length > 2 ? args[2] : "overview";

        ThemePreference preference = themeName.Equals("light", StringComparison.OrdinalIgnoreCase)
            ? ThemePreference.Light
            : ThemePreference.Dark;

        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        _ = app;

        if (pageName.Equals("dialog", StringComparison.OrdinalIgnoreCase))
        {
            ShellViewModel dialogVm = DesignData.CreateShellViewModel();
            var dialog = new CustomCurveWindow(
                dialogVm.Host,
                preference,
                motion: true,
                dialogVm.Overview.CpuTemp,
                dialogVm.Overview.GpuTemp);
            var dialogRoot = (FrameworkElement)dialog.Content;
            dialogRoot.Measure(new Size(980, 660));
            dialogRoot.Arrange(new Rect(0, 0, 980, 660));
            dialogRoot.UpdateLayout();

            const double dialogScale = 2.0;
            var dialogBitmap = new RenderTargetBitmap(
                (int)(980 * dialogScale),
                (int)(660 * dialogScale),
                96 * dialogScale,
                96 * dialogScale,
                PixelFormats.Pbgra32);
            dialogBitmap.Render(dialogRoot);

            var dialogEncoder = new PngBitmapEncoder();
            dialogEncoder.Frames.Add(BitmapFrame.Create(dialogBitmap));
            string? dialogDirectory = Path.GetDirectoryName(Path.GetFullPath(output));
            if (!string.IsNullOrEmpty(dialogDirectory))
            {
                Directory.CreateDirectory(dialogDirectory);
            }

            using (FileStream dialogStream = File.Create(output))
            {
                dialogEncoder.Save(dialogStream);
            }

            Console.WriteLine($"rendered dialog: {Path.GetFullPath(output)} (980x660 @{dialogScale}x, {themeName})");
            return 0;
        }
        if (pageName.Equals("tray", StringComparison.OrdinalIgnoreCase))
        {
            var trayVm = new TrayMenuViewModel(new DesignTrayHost());
            trayVm.Apply(new TrayStatus(71, 64, 2450, 2180, ThermalMode.GMode, "性能", "设备就绪", true, false));
            var trayWindow = new TrayFlyoutWindow { DataContext = trayVm };
            trayWindow.PrepareForScreenshot();
            var trayRoot = (FrameworkElement)trayWindow.Content;
            trayRoot.Measure(new Size(320, double.PositiveInfinity));
            double trayHeight = trayRoot.DesiredSize.Height;
            trayRoot.Arrange(new Rect(0, 0, 320, trayHeight));
            trayRoot.UpdateLayout();

            const double trayScale = 2.0;
            var trayBitmap = new RenderTargetBitmap(
                (int)(320 * trayScale),
                (int)(trayHeight * trayScale),
                96 * trayScale,
                96 * trayScale,
                PixelFormats.Pbgra32);
            trayBitmap.Render(trayRoot);

            var trayEncoder = new PngBitmapEncoder();
            trayEncoder.Frames.Add(BitmapFrame.Create(trayBitmap));
            string? trayDir = Path.GetDirectoryName(Path.GetFullPath(output));
            if (!string.IsNullOrEmpty(trayDir))
            {
                Directory.CreateDirectory(trayDir);
            }

            using (FileStream trayStream = File.Create(output))
            {
                trayEncoder.Save(trayStream);
            }

            Console.WriteLine($"rendered tray: {Path.GetFullPath(output)} (320x{trayHeight:0} @{trayScale}x, {themeName})");
            return 0;
        }
        const int width = 1080;
        const int height = 680;

        var shell = new Shell();
        ShellViewModel viewModel = DesignData.CreateShellViewModel();
        shell.Attach(viewModel);
        shell.SetTheme(preference);

        if (Enum.TryParse(pageName, ignoreCase: true, out AppPage page))
        {
            viewModel.CurrentPageKey = page;
        }

        shell.WindowStyle = WindowStyle.None;
        shell.ResizeMode = ResizeMode.NoResize;

        // 直接渲染窗口内容:离屏渲染 Window 本身不会应用模板(控件模板还没套上),
        // 渲染 Content 才能得到真实布局。
        var root = (FrameworkElement)shell.Content;
        shell.Measure(new Size(width, height));
        shell.Arrange(new Rect(0, 0, width, height));
        root.Measure(new Size(width, height));
        root.Arrange(new Rect(0, 0, width, height));
        root.UpdateLayout();

        if (args.Length > 3 && args[3].Equals("scroll", StringComparison.OrdinalIgnoreCase))
        {
            ScrollViewer? scroll = FindDescendant<ScrollViewer>(root);
            if (scroll is not null)
            {
                scroll.ScrollToVerticalOffset(scroll.ScrollableHeight);
                scroll.UpdateLayout();
                root.UpdateLayout();
            }
        }

        const double scale = 2.0;
        var bitmap = new RenderTargetBitmap(
            (int)(width * scale),
            (int)(height * scale),
            96 * scale,
            96 * scale,
            PixelFormats.Pbgra32);
        bitmap.Render(root);

        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        string? directory = Path.GetDirectoryName(Path.GetFullPath(output));
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        using (FileStream stream = File.Create(output))
        {
            encoder.Save(stream);
        }

        Console.WriteLine($"rendered: {Path.GetFullPath(output)} ({width}x{height} @{scale}x, {themeName}, {pageName})");
        app.Shutdown();
        return 0;
    }

    private static T? FindDescendant<T>(DependencyObject parent) where T : DependencyObject
    {
        int count = VisualTreeHelper.GetChildrenCount(parent);
        for (int i = 0; i < count; i++)
        {
            DependencyObject child = VisualTreeHelper.GetChild(parent, i);
            if (child is T match)
            {
                return match;
            }

            T? nested = FindDescendant<T>(child);
            if (nested is not null)
            {
                return nested;
            }
        }

        return null;
    }

    private sealed class DesignTrayHost : ITrayFlyoutHost
    {
        private readonly TrayStatus _status = new(71, 64, 2450, 2180, ThermalMode.GMode, "性能", "设备就绪", true, false);

        public TrayStatus GetStatus() => _status;

        public void ApplyMode(ThermalMode mode)
        {
        }

        public void ShowWindow(string page)
        {
        }

        public bool TrySetAutostart(bool enabled, out string? error)
        {
            error = null;
            return true;
        }

        public void RequestExit()
        {
        }
    }
}