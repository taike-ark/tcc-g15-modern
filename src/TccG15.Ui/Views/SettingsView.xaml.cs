using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Microsoft.Win32;
using TccG15.Core.Settings;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui.Views;

public partial class SettingsView : UserControl
{
    public SettingsView()
    {
        InitializeComponent();
        PreviewKeyDown += OnPreviewKeyDown;
    }

    private SettingsViewModel? ViewModel => DataContext as SettingsViewModel;

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        SettingsViewModel? viewModel = ViewModel;
        if (viewModel is null || !viewModel.WaitingForHotkey)
        {
            return;
        }

        if (e.Key == Key.Escape)
        {
            viewModel.CancelHotkeyCapture();
            e.Handled = true;
            return;
        }

        if (IsModifierOnly(e.Key))
        {
            // 只按修饰键不算录制完成;等真正的按键。
            return;
        }

        int virtualKey = KeyInterop.VirtualKeyFromKey(e.Key);
        if (virtualKey is <= 0 or > 0xFE)
        {
            return;
        }

        viewModel.ApplyHotkey(virtualKey, CurrentModifiers());
        e.Handled = true;
    }

    private static bool IsModifierOnly(Key key) => key
        is Key.LeftCtrl or Key.RightCtrl
        or Key.LeftAlt or Key.RightAlt
        or Key.LeftShift or Key.RightShift
        or Key.LWin or Key.RWin
        or Key.System;

    /// <summary>与 Win32 MOD_* 对齐:Alt=1、Ctrl=2、Shift=4、Win=8。</summary>
    private static int CurrentModifiers()
    {
        int modifiers = 0;
        ModifierKeys keys = Keyboard.Modifiers;
        if (keys.HasFlag(ModifierKeys.Alt))
        {
            modifiers |= 0x01;
        }

        if (keys.HasFlag(ModifierKeys.Control))
        {
            modifiers |= 0x02;
        }

        if (keys.HasFlag(ModifierKeys.Shift))
        {
            modifiers |= 0x04;
        }

        if (keys.HasFlag(ModifierKeys.Windows))
        {
            modifiers |= 0x08;
        }

        return modifiers;
    }

    private void RecordHotkeyButton_Click(object sender, RoutedEventArgs e)
    {
        ViewModel?.BeginHotkeyCapture();
        Focus();
        Keyboard.Focus(this);
    }

    private void CancelHotkeyButton_Click(object sender, RoutedEventArgs e) => ViewModel?.CancelHotkeyCapture();

    private void Theme_Click(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag } && ViewModel is SettingsViewModel viewModel &&
            Enum.TryParse(tag, ignoreCase: true, out ThemePreference theme))
        {
            viewModel.Theme = theme;
        }
    }

    private void TriggerDelay_Click(object sender, RoutedEventArgs e) => ApplyTaggedInt(sender, value => ViewModel!.TriggerDelaySeconds = value);

    private void ResetDelay_Click(object sender, RoutedEventArgs e) => ApplyTaggedInt(sender, value => ViewModel!.ResetDelaySeconds = value);

    private void Period_Click(object sender, RoutedEventArgs e) => ApplyTaggedInt(sender, value => ViewModel!.SamplePeriodMs = value);

    private void ApplyTaggedInt(object sender, Action<int> apply)
    {
        if (sender is FrameworkElement { Tag: string tag } && int.TryParse(tag, out int value) && ViewModel is not null)
        {
            apply(value);
        }
    }

    private void ExportSettings_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel is not SettingsViewModel viewModel)
        {
            return;
        }

        var dialog = new SaveFileDialog
        {
            Title = "导出配置",
            Filter = "JSON 文件 (*.json)|*.json",
            FileName = $"tcc-g15-settings-{DateTime.Now:yyyyMMdd-HHmm}.json",
            DefaultExt = ".json",
            AddExtension = true,
        };

        if (dialog.ShowDialog() == true)
        {
            viewModel.ExportSettings(dialog.FileName);
        }
    }

    private void ImportSettings_Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel is not SettingsViewModel viewModel)
        {
            return;
        }

        var dialog = new OpenFileDialog
        {
            Title = "导入配置",
            Filter = "JSON 文件 (*.json)|*.json",
            CheckFileExists = true,
        };

        if (dialog.ShowDialog() == true)
        {
            viewModel.ImportSettings(dialog.FileName);
        }
    }

    private void ElevateButton_Click(object sender, RoutedEventArgs e) => ViewModel?.RestartAsAdministrator();
}
