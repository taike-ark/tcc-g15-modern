using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using TccG15.Core.Settings;
using TccG15.Ui.Animation;
using TccG15.Ui.Controls;
using TccG15.Ui.Theming;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui.Views;

/// <summary>
/// 应用外壳：自绘标题栏 + 玻璃侧栏 + 内容宿主 + 状态栏 + 悬浮操作按钮。
/// 视觉/动效在这里收口：导航滑入、粘性弹簧指示块、页面滑入过渡、窄窗口自动收栏、FAB 弹簧悬停。
/// </summary>
public partial class Shell : Window
{
    private bool _closeAllowed;
    private bool _introPlayed;
    private int _lastPageIndex;
    private bool _customDialogOpen;

    public Shell()
    {
        InitializeComponent();
        Views.WindowCorners.Apply(this);
        Applying = ThemeManager.Apply(this, ThemePreference.System);
        StateChanged += (_, _) => UpdateMaximizeIcon();
        UpdateMaximizeIcon();
        Sidebar.ClipToBounds = true;
        Loaded += OnLoaded;
    }

    /// <summary>当前实际生效的主题(跟随系统时用于显示)。</summary>
    public ThemePreference Applying { get; private set; }

    public ShellViewModel? ViewModel => DataContext as ShellViewModel;

    public void SetTheme(ThemePreference preference)
    {
        Applying = ThemeManager.Apply(this, preference);
        ViewModel?.RefreshTheme();
        Backdrop.Refresh();
    }

    /// <summary>把 ViewModel 挂上窗口(宿主启动时调用一次)。</summary>
    public void Attach(ShellViewModel viewModel)
    {
        ArgumentNullException.ThrowIfNull(viewModel);
        DataContext = viewModel;
        viewModel.ThemeChanged += (_, preference) => SetTheme(preference);
        viewModel.PropertyChanged += OnViewModelPropertyChanged;
        viewModel.CustomCurveRequested += OnCustomCurveRequested;
        SetTheme(viewModel.Theme);
        _lastPageIndex = (int)viewModel.CurrentPageKey;
    }

    /// <summary>当前窗口位置与尺寸(宿主退出/隐藏前持久化用)。</summary>
    public (double Left, double Top, double Width, double Height) CurrentBounds =>
        (Left, Top, RestoreBounds.Width > 0 ? RestoreBounds.Width : Width,
            RestoreBounds.Height > 0 ? RestoreBounds.Height : Height);

    /// <summary>宿主决定退出时调用(绕过「最小化到托盘」拦截)。</summary>
    public void AllowClose() => _closeAllowed = true;

    protected override void OnClosing(CancelEventArgs e)
    {
        if (!_closeAllowed)
        {
            bool allow = ViewModel?.RequestClose() ?? true;
            if (!allow)
            {
                e.Cancel = true;
                Hide();
                return;
            }

            _closeAllowed = true;
        }

        base.OnClosing(e);
    }

    private bool MotionAllowed => ViewModel?.MotionEnabled == true && SystemParameters.ClientAreaAnimation;

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (_introPlayed)
        {
            return;
        }

        _introPlayed = true;

        if (MotionAllowed)
        {
            PlayIntro();
        }

        StartFabFloat();
    }

    /// <summary>模式条「自定义」:RadioButton 的 Click 在已选中时也会触发，因此 Custom 状态下也能重开弹窗。</summary>
    private void CustomMode_Click(object sender, RoutedEventArgs e) =>
        ViewModel?.OpenCustomCommand.Execute(null);

    private void OnCustomCurveRequested(object? sender, EventArgs e)
    {
        ShellViewModel? vm = ViewModel;
        if (vm is null || _customDialogOpen)
        {
            return;
        }

        _customDialogOpen = true;
        try
        {
            var dialog = new CustomCurveWindow(
                vm.Host,
                vm.Theme,
                vm.MotionEnabled,
                vm.Overview.CpuTemp,
                vm.Overview.GpuTemp)
            {
                Owner = this,
            };

            dialog.ShowDialog();
        }
        finally
        {
            _customDialogOpen = false;
            // 命令没有直接改模式:无论应用还是取消,都让分段控件按真实模式刷新一次。
            vm.Overview.RefreshMode();
        }
    }

    private void OnViewModelPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        switch (e.PropertyName)
        {
            case nameof(ShellViewModel.CurrentPageKey):
                OnPageChanged();
                break;
            case nameof(ShellViewModel.GlassEnabled):
            case nameof(ShellViewModel.MotionEnabled):
                Backdrop.Refresh();
                if (ViewModel?.MotionEnabled == false)
                {
                    StopFabFloat();
                }
                else
                {
                    StartFabFloat();
                }

                break;
        }
    }

    private void OnPageChanged()
    {
        ShellViewModel? vm = ViewModel;
        if (vm is null)
        {
            return;
        }

        int index = (int)vm.CurrentPageKey;
        int direction = index >= _lastPageIndex ? 1 : -1;
        _lastPageIndex = index;

        if (!MotionAllowed || !IsLoaded)
        {
            PageTransform.X = 0;
            PageHost.Opacity = 1;
            return;
        }

        // 右侧内容「弹出」提速：300ms 弹簧 + 180ms 淡入，切页干脆不拖沓。
        PageTransform.BeginAnimation(TranslateTransform.XProperty,
            Spring(0, from: direction * 24, milliseconds: 300, stiffness: 420, damping: 24));
        PageHost.BeginAnimation(OpacityProperty,
            new DoubleAnimation(1, TimeSpan.FromMilliseconds(180))
            {
                From = 0.4,
                EasingFunction = new QuadraticEase { EasingMode = EasingMode.EaseOut },
            });
    }


    private void PlayIntro()
    {
        FrameworkElement[] items = [NavOverview, NavCurve, NavHistory, NavSettings, NavDiagnostics];
        for (int i = 0; i < items.Length; i++)
        {
            FrameworkElement item = items[i];
            var transform = new TranslateTransform(-16, 0);
            item.RenderTransform = transform;
            item.Opacity = 0;

            int delay = i * 45;
            var opacity = new DoubleAnimation(1, TimeSpan.FromMilliseconds(360))
            {
                BeginTime = TimeSpan.FromMilliseconds(delay),
                EasingFunction = new QuadraticEase { EasingMode = EasingMode.EaseOut },
            };
            item.BeginAnimation(OpacityProperty, opacity);

            var slide = Spring(0, from: -16, milliseconds: 560, stiffness: 260, damping: 19);
            slide.BeginTime = TimeSpan.FromMilliseconds(delay);
            transform.BeginAnimation(TranslateTransform.XProperty, slide);
        }

        // 内容首屏：轻微上移淡入(只做一次，避免每页都"弹一下")。
        // 复用 XAML 里的 PageTransform，别替换 RenderTransform(否则后续页面过渡动画就丢了)。
        PageHost.Opacity = 0;
        PageTransform.BeginAnimation(TranslateTransform.YProperty,
            Spring(0, from: 10, milliseconds: 620, stiffness: 230, damping: 20));
        PageHost.BeginAnimation(OpacityProperty,
            new DoubleAnimation(1, TimeSpan.FromMilliseconds(420))
            {
                EasingFunction = new QuadraticEase { EasingMode = EasingMode.EaseOut },
            });
    }


    private void StartFabFloat()
    {
        if (!MotionAllowed)
        {
            return;
        }

        var bob = new DoubleAnimation(0, -5, TimeSpan.FromSeconds(2.6))
        {
            AutoReverse = true,
            RepeatBehavior = RepeatBehavior.Forever,
            EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        FabTranslate.BeginAnimation(TranslateTransform.YProperty, bob);
    }

    private void StopFabFloat() => FabTranslate.BeginAnimation(TranslateTransform.YProperty, null);

    private void FabButton_MouseEnter(object sender, System.Windows.Input.MouseEventArgs e)
    {
        AnimateFabScale(1.08);
    }

    private void FabButton_MouseLeave(object sender, System.Windows.Input.MouseEventArgs e)
    {
        AnimateFabScale(1.0);
    }

    private void AnimateFabScale(double target)
    {
        if (FabButton.RenderTransform is not ScaleTransform scale)
        {
            scale = new ScaleTransform(1, 1);
            FabButton.RenderTransform = scale;
            FabButton.RenderTransformOrigin = new Point(0.5, 0.5);
        }

        if (MotionAllowed)
        {
            scale.BeginAnimation(ScaleTransform.ScaleXProperty,
                Spring(target, from: scale.ScaleX, milliseconds: 260, stiffness: 520, damping: 24));
            scale.BeginAnimation(ScaleTransform.ScaleYProperty,
                Spring(target, from: scale.ScaleY, milliseconds: 260, stiffness: 520, damping: 24));
        }
        else
        {
            scale.ScaleX = target;
            scale.ScaleY = target;
        }
    }

    private static DoubleAnimation Spring(
        double to,
        double from,
        int milliseconds,
        double stiffness,
        double damping) =>
        new(to, TimeSpan.FromMilliseconds(milliseconds))
        {
            From = from,
            EasingFunction = new SpringEase { Stiffness = stiffness, Damping = damping },
        };

    private void MinimizeButton_Click(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;

    private void MaximizeButton_Click(object sender, RoutedEventArgs e) =>
        WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;

    private void CloseButton_Click(object sender, RoutedEventArgs e) => Close();

    private void UpdateMaximizeIcon()
    {
        if (MaximizeIcon is null)
        {
            return;
        }

        // 还原态用「两个叠起来的矩形」,最大化态用单个矩形。
        MaximizeIcon.Data = WindowState == WindowState.Maximized
            ? System.Windows.Media.Geometry.Parse("M4,6 L10,6 L10,12 M6,4 L12,4 L12,10 L6,10 Z")
            : System.Windows.Media.Geometry.Parse("M4,4 L12,4 L12,12 L4,12 Z");
    }
}
