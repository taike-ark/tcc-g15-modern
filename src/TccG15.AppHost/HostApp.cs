using System.Windows;
using System.Windows.Threading;

namespace TccG15.AppHost;

/// <summary>
/// WPF 应用对象:只负责「启动组合根 / 兜底未处理异常 / 退出时清理」。
/// 业务全在 <see cref="HostRuntime"/> 里,这里保持很薄。
/// </summary>
internal sealed class HostApp : Application
{
    private readonly CliOptions _cli;
    private HostRuntime? _runtime;
    private int _uiErrorCount;

    public HostApp(CliOptions cli)
    {
        _cli = cli;
        ShutdownMode = ShutdownMode.OnExplicitShutdown;
    }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);

        DispatcherUnhandledException += OnDispatcherUnhandledException;
        AppDomain.CurrentDomain.UnhandledException += OnDomainUnhandledException;
        SessionEnding += OnSessionEnding;

        _runtime = new HostRuntime(_cli, Dispatcher);
        try
        {
            _runtime.Start(this);
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            MessageBox.Show(
                "启动失败:" + ex.Message + "\n\n详细日志:" + Path.Combine(AppPaths.LogDirectory, "app.log"),
                "TCC-G15",
                MessageBoxButton.OK,
                MessageBoxImage.Error);
            Shutdown(1);
        }
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _runtime?.Dispose();
        base.OnExit(e);
    }

    private void OnDispatcherUnhandledException(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        // UI 线程异常:记录并吞掉。宁可界面卡一下,也不能让监控进程死掉
        // (失效保护还在采样线程里跑,但用户会失去可见性)。
        _uiErrorCount++;
        _runtime?.LogError($"界面异常 #{_uiErrorCount}:" + e.Exception);
        e.Handled = true;

        // 1 Hz 的 UpdateUi 出错时不能每秒弹模态框:只提示第一次,后续只落日志。
        if (_uiErrorCount == 1)
        {
            MessageBox.Show(
                "界面出现异常,程序会继续运行。后续同类异常只写入日志。\n\n" + e.Exception.Message,
                "TCC-G15",
                MessageBoxButton.OK,
                MessageBoxImage.Warning);
        }
    }

    private void OnDomainUnhandledException(object sender, UnhandledExceptionEventArgs e)
    {
        // 最终兜底:进程即将结束 → 尽量把模式恢复 Balanced,别让风扇被钉住。
        try
        {
            _runtime?.Dispose();
        }
        catch (Exception)
        {
            // 进程都要死了,这里不能再抛。
        }
    }

    private void OnSessionEnding(object sender, SessionEndingCancelEventArgs e)
    {
        try
        {
            _runtime?.Dispose();
        }
        catch (Exception)
        {
            // 关机路径同上。
        }
    }
}
