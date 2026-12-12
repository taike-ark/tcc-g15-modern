using System.Windows;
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
    private static ThemePreference _preference = ThemePreference.System;
    private static bool _watching;

    private const string DarkThemeSource = "pack://application:,,,/TccG15.Ui;component/Themes/Dark.xaml";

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
        _preference = preference;
        StartWatching();
        ThemePreference resolved = Resolve(preference);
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
        if (_watching)
        {
            return;
        }

        _watching = true;
        SystemEvents.UserPreferenceChanged += OnUserPreferenceChanged;
    }

    public static void StopWatching()
    {
        if (!_watching)
        {
            return;
        }

        _watching = false;
        SystemEvents.UserPreferenceChanged -= OnUserPreferenceChanged;
    }

    private static void OnUserPreferenceChanged(object sender, UserPreferenceChangedEventArgs e)
    {
        if (e.Category != UserPreferenceCategory.General || _preference != ThemePreference.System)
        {
            return;
        }

        Application.Current?.Dispatcher.BeginInvoke(new Action(() => Apply(ThemePreference.System)));
    }
}