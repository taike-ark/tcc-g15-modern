using System.Windows;
using System.Windows.Input;
using TccG15.Core.Settings;
using TccG15.Ui.Theming;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui.Views;

/// <summary>
/// 「自定义」二级弹窗:同时编辑 CPU/GPU 风扇曲线。
/// 应用 = 保存两条曲线 + 启用曲线控制 + 切到自定义模式;取消/关闭 = 不做任何修改。
/// </summary>
public partial class CustomCurveWindow : Window
{
    private readonly CustomCurveViewModel _viewModel;

    public CustomCurveWindow(IShellHost host, ThemePreference theme, bool motion, int? cpuTemp, int? gpuTemp)
    {
        ArgumentNullException.ThrowIfNull(host);

        InitializeComponent();
        _viewModel = new CustomCurveViewModel(host, cpuTemp, gpuTemp);
        DataContext = _viewModel;

        ThemeManager.Apply(this, theme);
        WindowCorners.Apply(this);

        Backdrop.Enabled = host.Settings.GlassEnabled;
        Backdrop.Motion = motion;

        KeyDown += OnKeyDown;
    }

    private void OnKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            DialogResult = false;
        }
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => DialogResult = false;

    private void Apply_Click(object sender, RoutedEventArgs e)
    {
        if (_viewModel.TryApply(out _))
        {
            DialogResult = true;
        }
    }
}
