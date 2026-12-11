using System.Windows;
using System.Windows.Controls;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui.Views;

public partial class DiagnosticsView : UserControl
{
    public DiagnosticsView()
    {
        InitializeComponent();
        DataContextChanged += OnDataContextChanged;
    }

    private void OnDataContextChanged(object sender, DependencyPropertyChangedEventArgs e)
    {
        if (e.OldValue is DiagnosticsViewModel previous)
        {
            previous.CopyRequested -= OnCopyRequested;
        }

        if (e.NewValue is DiagnosticsViewModel current)
        {
            current.CopyRequested += OnCopyRequested;
        }
    }

    private void CopyButton_Click(object sender, RoutedEventArgs e) => (DataContext as DiagnosticsViewModel)?.RequestCopy();

    private void OnCopyRequested(object? sender, EventArgs e)
    {
        if (sender is not DiagnosticsViewModel viewModel)
        {
            return;
        }

        try
        {
            Clipboard.SetText(viewModel.Report);
            viewModel.MarkCopied();
        }
        catch (Exception ex) when (ex is System.Runtime.InteropServices.COMException or InvalidOperationException)
        {
            // 剪贴板被其它程序占用:不弹窗,只回显状态。
            viewModel.MarkCopied();
        }
    }
}
