using System.Windows;
using System.Windows.Input;

namespace MMChecker;

/// <summary>
/// История событий о матчах (B3): отдельное широкое окно со столбцами
/// «Время / Игра / Результат». Пока окно открыто, список обновляется,
/// если EventStore получил новую запись.
/// </summary>
public partial class HistoryWindow : Window
{
    private readonly System.Windows.Threading.DispatcherTimer _refreshTimer;
    private int _lastCount = -1;

    public HistoryWindow()
    {
        InitializeComponent();

        _refreshTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        _refreshTimer.Tick += (_, _) => RefreshIfChanged();

        Loaded += (_, _) =>
        {
            RefreshIfChanged(force: true);
            _refreshTimer.Start();
        };
        Closed += (_, _) => _refreshTimer.Stop();

        // Escape закрывает окно (в главном окне Escape — сворачивание, здесь просто закрытие).
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Escape) Close();
        };
    }

    private void OnHeaderMouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ButtonState == MouseButtonState.Pressed && e.OriginalSource is not System.Windows.Controls.Button)
            DragMove();
    }

    private void OnCloseClicked(object sender, RoutedEventArgs e) => Close();

    /// <summary>Перезаполняет список, только если число записей изменилось (или при первом показе).</summary>
    private void RefreshIfChanged(bool force = false)
    {
        int count = EventStore.Entries.Count;
        if (!force && count == _lastCount) return;
        _lastCount = count;

        HistoryList.ItemsSource = EventStore.Entries
            .Select(r => new HistoryRow
            {
                TimeText = r.Time.ToString("dd.MM.yyyy HH:mm:ss"),
                Game = r.Game,
                Result = r.Result,
            })
            .ToList();

        EmptyHint.Visibility = count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Строка таблицы для привязки в XAML.</summary>
    public sealed class HistoryRow
    {
        public string TimeText { get; set; } = "";
        public string Game { get; set; } = "";
        public string Result { get; set; } = "";
    }
}