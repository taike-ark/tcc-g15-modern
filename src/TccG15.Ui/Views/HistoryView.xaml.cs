using System.Windows;
using System.Windows.Controls;
using Microsoft.Win32;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui.Views;

public partial class HistoryView : UserControl
{
    public HistoryView()
    {
        InitializeComponent();
        DataContextChanged += OnDataContextChanged;
    }

    private void OnDataContextChanged(object sender, DependencyPropertyChangedEventArgs e)
    {
        if (e.OldValue is HistoryViewModel previous)
        {
            previous.ExportRequested -= OnExportRequested;
        }

        if (e.NewValue is HistoryViewModel current)
        {
            current.ExportRequested += OnExportRequested;
        }
    }

    private void OnExportRequested(object? sender, EventArgs e)
    {
        if (sender is not HistoryViewModel viewModel)
        {
            return;
        }

        var dialog = new SaveFileDialog
        {
            Title = "导出温度历史",
            Filter = "CSV 文件 (*.csv)|*.csv",
            FileName = $"tcc-g15-history-{DateTime.Now:yyyyMMdd-HHmm}.csv",
            DefaultExt = ".csv",
            AddExtension = true,
        };

        if (dialog.ShowDialog() == true)
        {
            viewModel.ExportCsv(dialog.FileName);
        }
    }
}
