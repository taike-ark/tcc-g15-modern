using System.Windows;
using System.Windows.Threading;
using Microsoft.Win32;
using TccG15.Core.Settings;

namespace TccG15.Ui.Theming;

/// <summary>
/// 主题切换:替换**应用级**合并字典里的颜色字典,所有引用都用 <c>DynamicResource</c>,
/// 因此不需要重建窗口;代码里按语义键取色(<see cref="ThemeBrushes"/>)也能命中。
/// </summary>
public static class ThemeManager
{
    private const string LightThemeSource = "pack://application:,,,/TccG15.Ui;component/Themes/Light.xaml";
    private static readonly object _sync = new();
    private static ThemePreference _preference = ThemePreference.System;
    private static ThemePreference _appliedResolved = ThemePreference.Dark;
    private static bool _watching;
    private static bool _themeApplyQueued;

    private const string DarkThemeSource = "pack://application:,,,/TccG15.Ui;component/Themes/Dark.xaml";

    /// <summary>最近一次请求的主题(供独立弹窗初始化资源字典)。</summary>
    public static ThemePreference CurrentPreference
    {
        get
        {
            lock (_sync)
            {
                return _preference;
            }
        }
    }

    public static bool IsSystemLight()
    {
        try
        {
            object? value = Registry.GetValue(
                @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme",
                null);
            return value is int i && i != 0;
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or System.Security.SecurityException or IOException)
        {
            return false;
        }
    }

    public static ThemePreference Resolve(ThemePreference preference) =>
        preference == ThemePreference.System
            ? (IsSystemLight() ? ThemePreference.Light : ThemePreference.Dark)
            : preference;

    /// <summary>应用到整个应用(推荐入口)。返回实际生效的主题(便于 UI 显示)。</summary>
    public static ThemePreference Apply(ThemePreference preference) => Apply(null, preference);

    /// <summary>
    /// 应用主题。<paramref name="element"/> 非空时同时替换该元素上的主题字典
    /// (为「只给某个预览窗口换肤」保留的入口);应用级字典始终优先更新。
    /// </summary>
    public static ThemePreference Apply(FrameworkElement? element, ThemePreference preference)
    {
        lock (_sync)
        {
            _preference = preference;
        }

        StartWatching();
        ThemePreference resolved = Resolve(preference);
        lock (_sync)
        {
            _appliedResolved = resolved;
        }
        var uri = new Uri(resolved == ThemePreference.Light ? LightThemeSource : DarkThemeSource, UriKind.Absolute);
        var dictionary = new ResourceDictionary { Source = uri };

        ResourceDictionary? applicationResources = Application.Current?.Resources;
        if (applicationResources is not null)
        {
            Replace(dictionary, applicationResources);
        }

        if (element is not null)
        {
            // 窗口自己合并了「兜底主题」时同步替换,避免同一窗口里两套颜色打架。
            Replace(dictionary, element.Resources);
        }

        return resolved;
    }

    private static void Replace(ResourceDictionary dictionary, ResourceDictionary target)
    {
        ResourceDictionary? existing = null;
        foreach (ResourceDictionary merged in target.MergedDictionaries)
        {
            string? source = merged.Source?.OriginalString;
            if (source is not null && (source.EndsWith("Dark.xaml", StringComparison.OrdinalIgnoreCase) ||
                                       source.EndsWith("Light.xaml", StringComparison.OrdinalIgnoreCase)))
            {
                existing = merged;
                break;
            }
        }

        if (existing is not null)
        {
            int index = target.MergedDictionaries.IndexOf(existing);
            target.MergedDictionaries[index] = dictionary;
        }
        else
        {
            target.MergedDictionaries.Add(dictionary);
        }
    }

    /// <summary>监听系统深浅色变化,只在「跟随系统」时重新 Apply。</summary>
    public static void StartWatching()
    {
        lock (_sync)
        {
            if (_watching)
            {
                return;
            }

            _watching = true;
            SystemEvents.UserPreferenceChanged += OnUserPreferenceChanged;
        }
    }

    public static void StopWatching()
    {
        lock (_sync)
        {
            if (!_watching)
            {
                return;
            }

            _watching = false;
            SystemEvents.UserPreferenceChanged -= OnUserPreferenceChanged;
        }
    }

    private static void OnUserPreferenceChanged(object sender, UserPreferenceChangedEventArgs e)
    {
        // 系统深浅色切换在部分版本上报 VisualStyle/Color,只认 General 会漏。
        // 这里接受所有分类,但按「解析后的主题」去重,而不是用固定时间窗:
        // 事件可能早于注册表更新到达,时间窗会把随后携带新值的事件一起丢掉。
        ThemePreference resolved;
        lock (_sync)
        {
            if (_preference != ThemePreference.System)
            {
                return;
            }
        }

        resolved = Resolve(ThemePreference.System);
        lock (_sync)
        {
            if (resolved == _appliedResolved || _themeApplyQueued)
            {
                return;
            }

            _themeApplyQueued = true;
        }

        try
        {
            Dispatcher? dispatcher = Application.Current?.Dispatcher;
            if (dispatcher is null)
            {
                lock (_sync)
                {
                    _themeApplyQueued = false;
                }

                return;
            }

            dispatcher.BeginInvoke(new Action(() =>
            {
                try
                {
                    Apply(ThemePreference.System);
                }
                finally
                {
                    lock (_sync)
                    {
                        _themeApplyQueued = false;
                    }
                }
            }));
        }
        catch (InvalidOperationException)
        {
            // 应用正在退出,Dispatcher 已关闭;释放排队标记后忽略。
            lock (_sync)
            {
                _themeApplyQueued = false;
            }
        }
    }
}
