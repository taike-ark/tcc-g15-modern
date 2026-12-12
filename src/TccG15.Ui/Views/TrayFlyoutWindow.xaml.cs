using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace TccG15.Ui.Views;

/// <summary>
/// 托盘右键弹出层。无边框、透明窗口;内容用 <see cref="Controls.GlassSurface"/> 的实色快路径,
/// 不创建 GlassBackdrop,所以没有常驻位图/模糊开销。
/// </summary>
public partial class TrayFlyoutWindow : Window
{
    public TrayFlyoutWindow()
    {
        // 独立 Window 不继承 Shell 的窗口级资源:自带 Common + 当前主题,
        // 否则 StaticResource(Text.H2/ChipButton/ToggleSwitch...)会解析失败。
        Resources.MergedDictionaries.Add(new ResourceDictionary
        {
            Source = new Uri("pack://application:,,,/TccG15.Ui;component/Themes/Common.xaml"),
        });
        Theming.ThemeManager.Apply(this, Theming.ThemeManager.CurrentPreference);

        InitializeComponent();
        KeyboardNavigation.SetTabNavigation(this, KeyboardNavigationMode.Cycle);
        Loaded += OnLoaded;
    }

    public void FocusFirst() => ShowWindowButton.Focus();

    /// <summary>离屏快照/设计时用:跳过弹出动画,直接显示最终状态。</summary>
    public void PrepareForScreenshot()
    {
        Root.Opacity = 1;
        RootTransform.Y = 0;
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (!SystemParameters.ClientAreaAnimation)
        {
            Root.Opacity = 1;
            RootTransform.Y = 0;
            return;
        }

        Root.BeginAnimation(OpacityProperty,
            new DoubleAnimation(1, TimeSpan.FromMilliseconds(120))
            {
                From = 0,
                EasingFunction = new QuadraticEase { EasingMode = EasingMode.EaseOut },
            });
        RootTransform.BeginAnimation(TranslateTransform.YProperty,
            new DoubleAnimation(0, TimeSpan.FromMilliseconds(120))
            {
                From = 4,
                EasingFunction = new QuadraticEase { EasingMode = EasingMode.EaseOut },
            });
    }

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            Close();
            return;
        }

        FocusNavigationDirection? direction = e.Key switch
        {
            Key.Up => FocusNavigationDirection.Up,
            Key.Down => FocusNavigationDirection.Down,
            Key.Left => FocusNavigationDirection.Left,
            Key.Right => FocusNavigationDirection.Right,
            _ => null,
        };
        if (direction is { } move && MoveFocus(new TraversalRequest(move)))
        {
            e.Handled = true;
        }
    }
}
