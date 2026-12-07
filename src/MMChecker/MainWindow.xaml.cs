using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using WpfColor = System.Windows.Media.Color;
using WpfColorConverter = System.Windows.Media.ColorConverter;
using Application = System.Windows.Application;
using Size = System.Windows.Size;

namespace MMChecker;

/// <summary>
/// Единое окно приложения: главная страница и страница настроек переключаются
/// без отдельного диалога. Окно без рамки Windows — весь дизайн рисуем сами.
/// </summary>
public partial class MainWindow : Window
{
    // Палитра читается из App.xaml — единственный источник цветов.
    // Значения-фолбэки используются, только если ресурс не найден (не должно случиться).
    private static readonly WpfColor Accent = ResBrushColor("AccentBrush", "#5B7CFA");
    private static readonly WpfColor Success = ResBrushColor("SuccessBrush", "#3FB27F");
    private static readonly WpfColor Warning = ResBrushColor("WarningBrush", "#E3B341");
    private static readonly WpfColor Error = ResBrushColor("ErrorBrush", "#E06C6C");
    private static readonly WpfColor Idle = ResBrushColor("IdleBrush", "#6B7075");
    private static readonly WpfColor TextPrimary = ResBrushColor("TextPrimaryBrush", "#ECEEF0");
    private static readonly WpfColor TextSecondary = ResBrushColor("TextSecondaryBrush", "#8B9096");

    // Таймаут пользовательских сетевых операций.
    private static readonly TimeSpan NetworkTimeout = TimeSpan.FromSeconds(15);

    private static WpfColor ResBrushColor(string key, string fallback)
    {
        if (Application.Current?.TryFindResource(key) is SolidColorBrush brush) return brush.Color;
        return (WpfColor)WpfColorConverter.ConvertFromString(fallback);
    }

    private const string GameRunningSubtitle = "Отслеживание активно — ждём сигнал о матче.";
    private const string WaitingSubtitle = "Приложение активно. Уведомление придёт при поиске матча.";

    private readonly AppSettings _settings;
    private readonly GameMonitor _monitor;
    private readonly TrayIconNative _trayIcon;
    private readonly Notifier _notifier;
    private readonly System.Windows.Threading.DispatcherTimer _revertTimer;
    private readonly System.Windows.Threading.DispatcherTimer _linkCheckTimer;
    private readonly List<GameEntry> _games;

    private string _currentGame = "";
    private bool _allowExit;

    public MainWindow()
    {
        InitializeComponent();

        _settings = SettingsStore.Load();
        _games = GameCatalog.Load();

        // Значок в системном трее (чистый Win32, без WinForms).
        _trayIcon = new TrayIconNative(TrayIconFactory.CreateIconHandle());
        _trayIcon.OpenRequested += ShowFromTray; // двойной клик или пункт меню «Открыть MMChecker»
        _trayIcon.ExitRequested += ExitApp;
        _trayIcon.Text = "MMChecker — ожидание игры";

        _notifier = new Notifier(_trayIcon);

        _monitor = new GameMonitor(_games);
        _monitor.GameStarted += OnGameStarted;
        _monitor.GameStopped += OnGameStopped;
        _monitor.MatchFound += OnMatchFound;

        // Через 90 секунд статус «Матч найден» возвращается к «Игра запущена».
        _revertTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(90_000) };
        _revertTimer.Tick += (_, _) =>
        {
            _revertTimer.Stop();
            if (_monitor.GameIsRunning)
            {
                UpdateStatusButton();
                SetStatus(Accent, $"{_currentGame} запущена", GameRunningSubtitle);
            }
        };

        // Escape повторяет поведение кнопки закрытия (уважает выбор «сворачивать в трей / выйти»).
        PreviewKeyDown += OnPreviewKeyDown;

        // Начальное состояние элементов настроек (события Checked/Unchecked сработают и сохранят те же значения).
        AutostartCheck.IsChecked = _settings.AutostartEnabled;
        TrayRadio.IsChecked = _settings.MinimizeToTray;
        ExitRadio.IsChecked = !_settings.MinimizeToTray;
        AutoPauseCheck.IsChecked = _settings.AutoPauseDuringGame;
        _monitor.AutoPauseDuringGame = _settings.AutoPauseDuringGame;

        // Версия в футере (B5).
        var v = UpdateChecker.CurrentVersion;
        VersionText.Text = $"v{v.Major}.{v.Minor}.{v.Build}";

        if (_settings.TrackingEnabled) _monitor.Start();
        ApplyConnectionState();
        UpdateStatusForCurrentState();

        // Тихая проверка обновлений при запуске — не блокирует интерфейс.
        _ = CheckForUpdatesAsync(silent: true);

        // Тихая проверка привязки кода при запуске (без уведомлений в Telegram).
        _ = VerifyConnectionWithServerAsync();

        // Периодическая тихая проверка привязки: если код отвязали в боте (/unlink),
        // приложение само переведёт статус в «не подключено».
        _linkCheckTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMinutes(5) };
        _linkCheckTimer.Tick += (_, _) => _ = VerifyConnectionWithServerAsync();
        _linkCheckTimer.Start();
    }

    // ---------- обновления ----------

    /// <summary>
    /// Проверяет наличие новой версии на GitHub. silent=true — при запуске (окно только если есть обновление),
    /// silent=false — ручная проверка из настроек с текстовым отчётом.
    /// </summary>
    private async Task CheckForUpdatesAsync(bool silent)
    {
        if (!silent)
        {
            UpdateStatusText.Text = "Проверяю обновления…";
            UpdateStatusText.Foreground = new SolidColorBrush(TextSecondary);
        }

        UpdateInfo? info;
        using (var cts = new CancellationTokenSource(NetworkTimeout))
        {
            try
            {
                info = await UpdateChecker.GetLatestAsync(_settings, cts.Token);
            }
            catch
            {
                if (!silent) SetUpdateStatus("Не удалось связаться с GitHub и сервером обновлений. Проверьте подключение к интернету.", Error);
                return;
            }
        }

        if (info == null || !UpdateChecker.IsNewer(info.Tag))
        {
            // Короткий текст без номера версии — умещается в одну строку и не растягивает окно.
            SetUpdateStatus("Установлена актуальная версия.", Success);
            return;
        }

        // Пользователь уже скрывал именно эту версию — молчим.
        if (string.Equals(_settings.SkippedUpdateTag, info.Tag, StringComparison.OrdinalIgnoreCase))
            return;

        var prompt = new UpdatePromptWindow(info.Tag, UpdateChecker.CurrentVersion) { Owner = this };
        prompt.ShowDialog();

        switch (prompt.Result)
        {
            case UpdatePromptWindow.Choice.Install:
                await InstallUpdateAsync(info);
                break;
            case UpdatePromptWindow.Choice.NeverForThisVersion:
                _settings.SkippedUpdateTag = info.Tag;
                SettingsStore.Save(_settings);
                if (!silent) SetUpdateStatus("Предложения обновлений этой версии скрыты.", TextSecondary);
                break;
        }
    }

    private async Task InstallUpdateAsync(UpdateInfo info)
    {
        _notifier.Show("MMChecker", "Скачиваю обновление…", 4000);
        try
        {
            await UpdateChecker.DownloadAndApplyAsync(info);
        }
        catch (Exception ex)
        {
            _notifier.Show("MMChecker", $"Не удалось установить обновление: {ex.Message}", 8000);
        }
    }

    private void SetUpdateStatus(string text, WpfColor color)
    {
        UpdateStatusText.Text = text;
        UpdateStatusText.Foreground = new SolidColorBrush(color);
    }

    private async void OnCheckUpdatesClicked(object sender, RoutedEventArgs e)
    {
        CheckUpdateButton.IsEnabled = false;
        try
        {
            await CheckForUpdatesAsync(silent: false);
        }
        finally
        {
            CheckUpdateButton.IsEnabled = true;
        }
    }

    // ---------- история событий (B3) ----------

    private HistoryWindow? _historyWindow;

    /// <summary>Открывает окно истории событий (одно окно; повторный клик — активация открытого).</summary>
    private void OnHistoryOpenClicked(object sender, RoutedEventArgs e)
    {
        if (_historyWindow != null)
        {
            _historyWindow.Activate();
            return;
        }
        _historyWindow = new HistoryWindow { Owner = this };
        _historyWindow.Closed += (_, _) => _historyWindow = null;
        _historyWindow.Show();
    }

    // ---------- настройки: поведение и данные ----------

    /// <summary>Автопауза во время игры (B6): не слать уведомление, если окно игры в фокусе.</summary>
    private void OnAutoPauseChanged(object sender, RoutedEventArgs e)
    {
        _settings.AutoPauseDuringGame = AutoPauseCheck.IsChecked == true;
        SettingsStore.Save(_settings);
        _monitor.AutoPauseDuringGame = _settings.AutoPauseDuringGame;
    }

    /// <summary>Открывает папку данных %APPDATA%\MMChecker (B1).</summary>
    private void OnOpenDataFolderClicked(object sender, RoutedEventArgs e)
    {
        try
        {
            string dir = System.IO.Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "MMChecker");
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(dir) { UseShellExecute = true });
        }
        catch
        {
            // не критично
        }
    }

    /// <summary>Открывает главную страницу репозитория в браузере.</summary>
    private void OnGitHubClicked(object sender, RoutedEventArgs e)
    {
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("https://github.com/Rowyll/MMChecker")
            {
                UseShellExecute = true
            });
        }
        catch
        {
            // не критично
        }
    }

    // ---------- навигация между страницами ----------

    /// <summary>Перетаскивание окна только из области заголовка; нажатия на кнопки игнорируются.</summary>
    private void OnChromeMouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ChangedButton != MouseButton.Left || e.ButtonState != MouseButtonState.Pressed) return;

        // Не начинаем перетаскивание, если нажатие пришлось на интерактивный элемент —
        // иначе клик по кнопке может «съедаться» циклом DragMove.
        for (var d = e.OriginalSource as DependencyObject; d != null; d = VisualTreeHelper.GetParent(d))
        {
            if (d is System.Windows.Controls.Primitives.ButtonBase) return;
        }

        DragMove();
    }

    private void OnSettingsClicked(object sender, RoutedEventArgs e)
    {
        RefreshConnectionStatus();
        ShowSettingsPage(true);
    }

    private void OnBackClicked(object sender, RoutedEventArgs e)
    {
        ShowSettingsPage(false);
        UpdateStatusForCurrentState();
    }

    private bool _pageAnimating;

    /// <summary>
    /// Переключение главной страницы и настроек с плавной анимацией высоты окна (~180 мс).
    /// На странице настроек шестерёнка скрыта — возврат выполняется кнопкой «Назад».
    /// </summary>
    private void ShowSettingsPage(bool settings)
    {
        bool currentlySettings = SettingsPage.Visibility == Visibility.Visible;
        if (_pageAnimating || currentlySettings == settings) return;
        _pageAnimating = true;

        // Фиксируем высоту, чтобы анимировать её вместо мгновенного SizeToContent.
        SizeToContent = SizeToContent.Manual;
        Height = ActualHeight > 0 ? ActualHeight : Height;

        MainPage.Visibility = settings ? Visibility.Collapsed : Visibility.Visible;
        SettingsPage.Visibility = settings ? Visibility.Visible : Visibility.Collapsed;
        AppNameText.Visibility = settings ? Visibility.Collapsed : Visibility.Visible;
        BackButton.Visibility = settings ? Visibility.Visible : Visibility.Collapsed;
        SettingsIconButton.Visibility = settings ? Visibility.Collapsed : Visibility.Visible;

        // Измеряем новую желаемую высоту контента.
        double targetHeight = Height;
        if (Content is FrameworkElement root)
        {
            root.Measure(new Size(Width, double.PositiveInfinity));
            targetHeight = Math.Max(root.DesiredSize.Height, 1);
        }

        var anim = new DoubleAnimation(Height, targetHeight, TimeSpan.FromMilliseconds(180))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut }
        };
        anim.Completed += (_, _) =>
        {
            BeginAnimation(HeightProperty, null);
            SizeToContent = SizeToContent.Height;
            _pageAnimating = false;
        };
        BeginAnimation(HeightProperty, anim);
    }

    /// <summary>Открывает бота в Telegram: сначала через протокол tg://, при неудаче — веб-версия.</summary>
    private void OnBotLinkClicked(object sender, RoutedEventArgs e)
    {
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("tg://resolve?domain=mmchecking_bot")
            {
                UseShellExecute = true
            });
        }
        catch
        {
            try
            {
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("https://t.me/mmchecking_bot")
                {
                    UseShellExecute = true
                });
            }
            catch
            {
                // не критично — пользователь может открыть бота вручную
            }
        }
    }

    // ---------- кнопка статуса ----------

    private void OnStatusButtonClick(object sender, MouseButtonEventArgs e)
    {
        if (!IsTelegramReady())
        {
            OnSettingsClicked(sender, new RoutedEventArgs());
            return;
        }

        _settings.TrackingEnabled = !_settings.TrackingEnabled;
        SettingsStore.Save(_settings);

        if (_settings.TrackingEnabled) _monitor.Start();
        else _monitor.Stop();

        UpdateStatusForCurrentState();
    }

    private bool IsTelegramReady() => !string.IsNullOrWhiteSpace(_settings.LinkedCode);

    /// <summary>Состояние круглой кнопки статуса: жёлтый «!» / зелёный пуск / красный стоп, со свечением.</summary>
    private void UpdateStatusButton()
    {
        WpfColor color;
        string tooltip;
        int glyph; // 0 — восклицательный знак, 1 — пуск, 2 — стоп

        if (!IsTelegramReady())
        {
            color = Warning;
            glyph = 0;
            tooltip = "Бот не настроен";
        }
        else if (_settings.TrackingEnabled)
        {
            color = Error;
            glyph = 2;
            tooltip = "Отслеживание активно — нажмите, чтобы остановить";
        }
        else
        {
            color = Success;
            glyph = 1;
            tooltip = "Нажмите, чтобы включить отслеживание";
        }

        var brush = new SolidColorBrush(color);
        GlyphWarning.Visibility = glyph == 0 ? Visibility.Visible : Visibility.Collapsed;
        GlyphPlay.Visibility = glyph == 1 ? Visibility.Visible : Visibility.Collapsed;
        GlyphStop.Visibility = glyph == 2 ? Visibility.Visible : Visibility.Collapsed;
        GlyphWarning.Foreground = brush;
        GlyphPlay.Fill = brush;
        GlyphStop.Fill = brush;

        // Кольцо и свечение — того же цвета, что и глиф.
        StatusRing.Stroke = brush;
        StatusGlow.Color = color;
        StatusGlow.Opacity = 0.55;

        StatusButtonHost.ToolTip = tooltip;
    }

    private void UpdateStatusForCurrentState()
    {
        UpdateStatusButton();

        if (!_settings.TrackingEnabled)
        {
            SetStatus(Idle, "Отслеживание выключено", "Нажмите кнопку запуска, чтобы включить отслеживание.");
        }
        else if (_monitor.GameIsRunning)
        {
            SetStatus(Accent, $"{_currentGame} запущена", GameRunningSubtitle);
        }
        else
        {
            SetStatus(Idle, "Ожидание запуска игры", WaitingSubtitle);
        }

        FooterText.Text = IsTelegramReady()
            ? $"Telegram: подключено — код {_settings.LinkedCode}. Уведомления о матчах будут приходить в Telegram."
            : "Telegram: не подключено. Откройте бота, отправьте ему любое сообщение и введите полученный код подключения в настройках.";
    }

    private void SetStatus(WpfColor titleColor, string title, string subtitle)
    {
        StatusTitle.Text = title;
        StatusTitle.Foreground = titleColor == Idle
            ? new SolidColorBrush(TextPrimary)
            : new SolidColorBrush(titleColor);
        StatusSubtitle.Text = subtitle;

        string text = $"MMChecker — {title}";
        if (text.Length > 127) text = text[..127];
        _trayIcon.Text = text;
    }

    // ---------- события монитора игр ----------

    private void OnGameStarted(string game)
    {
        Dispatcher.BeginInvoke(() =>
        {
            _currentGame = game;
            GameRowText.Text = $"Отслеживаются игры: {game}";
            GameRowState.Text = "запущена";
            GameRowState.Foreground = new SolidColorBrush(Accent);
            GameRow.Visibility = Visibility.Visible;

            UpdateStatusButton();
            SetStatus(Accent, $"{game} запущена", GameRunningSubtitle);
        });
    }

    private void OnGameStopped()
    {
        Dispatcher.BeginInvoke(() =>
        {
            _revertTimer.Stop();
            GameRow.Visibility = Visibility.Collapsed;
            UpdateStatusButton();
            SetStatus(Idle, "Ожидание запуска игры", WaitingSubtitle);
        });
    }

    private void OnMatchFound(string game)
    {
        DebugLog.Write($"MATCH FOUND: {game}");
        // На самом ПК уведомление не показываем: пользователь и так видит мигание игры на панели задач.
        Dispatcher.BeginInvoke(() =>
        {
            SetStatus(Success, "Матч найден", $"Время: {DateTime.Now:HH:mm:ss}");
            _revertTimer.Start();
        });

        // Отправка в Telegram не блокирует интерфейс.
        string time = DateTime.Now.ToString("HH:mm:ss");
        _ = Task.Run(async () =>
        {
            try
            {
                var (ok, message) = await TelegramServerClient.NotifyAsync(_settings,
                    $"{game} — матч найден! ({time})\nВозвращайтесь в игру.");
                DebugLog.Write($"Notify матч: ok={ok} сообщение='{message}'");
                EventStore.Add(game, ok, ok ? null : message);
                if (!ok)
                {
                    _ = Dispatcher.BeginInvoke(new Action(() => _notifier.Show("Telegram", $"Ошибка отправки: {message}", 6000)));
                }
            }
            catch (Exception ex)
            {
                // Сеть может быть недоступна — уведомление в трей уже показано.
                EventStore.Add(game, false, ex.Message);
            }
        });
    }

    // ---------- настройки: Telegram ----------

    private void RefreshConnectionStatus()
    {
        // Мгновенное локальное состояние, затем тихая проверка на сервере (без уведомлений в Telegram).
        ApplyConnectionState();
        _ = VerifyConnectionWithServerAsync();
    }

    private void ApplyConnectionState(string? invalidCodeText = null)
    {
        bool connected = IsTelegramReady();
        ConnDot.Fill = new SolidColorBrush(connected ? Success : Idle);
        ConnLabel.Text = connected ? "Подключено" : (invalidCodeText ?? "Не подключено");

        // Единственная кнопка подключения: когда бот подключён — только «Отключить», иначе — только «Подключить».
        DisconnectButton.Visibility = connected ? Visibility.Visible : Visibility.Collapsed;
        ConnectButton.Visibility = connected ? Visibility.Collapsed : Visibility.Visible;
        CodeBox.IsEnabled = !connected;
    }

    /// <summary>
    /// Тихо спрашивает сервер, привязан ли сохранённый код. Если код отвязали в боте —
    /// чистим его локально и переводим интерфейс в состояние «не подключено».
    /// </summary>
    private async Task VerifyConnectionWithServerAsync()
    {
        if (!IsTelegramReady()) return;

        var check = await TelegramServerClient.CheckLinkAsync(_settings, _settings.LinkedCode);
        if (check == TelegramServerClient.LinkCheck.NotLinked)
        {
            _settings.LinkedCode = "";
            SettingsStore.Save(_settings);
            ApplyConnectionState("Неверный код");
            UpdateStatusForCurrentState();
            // Один раз сообщаем в трее, что код отвязан; дальше IsTelegramReady() == false и проверка молчит.
            _notifier.Show("MMChecker", "Код был отвязан в боте. Подключение сброшено — введите новый код, чтобы снова получать уведомления.", 8000);
        }
    }

    private async void OnConnectClicked(object sender, RoutedEventArgs e)
    {
        string code = CodeBox.Text.Trim().ToUpperInvariant();
        if (!TelegramServerClient.IsValidConnectionCode(code))
        {
            SetResult("Код подключения не распознан. Скопируйте его из бота целиком (12 символов).", Error);
            return;
        }

        // На время запроса блокируем кнопки и показываем состояние — иначе пользователь
        // ждёт до двух таймаутов без обратной связи и может кликать повторно.
        using var cts = new CancellationTokenSource(NetworkTimeout);
        ConnectButton.IsEnabled = false;
        TestButton.IsEnabled = false;
        SetResult("Проверяю код на сервере…", TextSecondary);
        try
        {
            var (ok, message) = await TelegramServerClient.CheckCodeAsync(_settings, code, cts.Token);
            if (!ok)
            {
                SetResult(message, Error);
                return;
            }

            _settings.LinkedCode = code;
            SettingsStore.Save(_settings);
            RefreshConnectionStatus();
            UpdateStatusForCurrentState();

            SetResult("Номер подтверждён сервером. Отправляю подтверждение…", TextSecondary);
            var (sentOk, sentMessage) = await TelegramServerClient.NotifyAsync(_settings,
                "MMChecker: подключение установлено.\nУведомления о найденных матчах будут приходить в этот чат.", cts.Token);

            if (sentOk) SetResult("Подключено. Тестовое сообщение отправлено.", Success);
            else SetResult($"Номер принят, но сообщение не доставлено: {sentMessage}", Error);
        }
        catch (OperationCanceledException)
        {
            SetResult($"Сервер не ответил за {NetworkTimeout.TotalSeconds:0} секунд. Проверьте подключение к интернету и попробуйте ещё раз.", Error);
        }
        finally
        {
            ConnectButton.IsEnabled = true;
            TestButton.IsEnabled = true;
        }
    }

    private void OnDisconnectClicked(object sender, RoutedEventArgs e)
    {
        _settings.LinkedCode = "";
        SettingsStore.Save(_settings);
        RefreshConnectionStatus();
        UpdateStatusForCurrentState();
        SetResult("Telegram отключён в приложении. Чтобы отвязать номер и на сервере, отправьте боту команду /unlink.", Idle);
    }

    private async void OnTestClicked(object sender, RoutedEventArgs e)
    {
        _notifier.Show("MMChecker", "Отправляю тестовое сообщение в Telegram…");

        using var cts = new CancellationTokenSource(NetworkTimeout);
        string originalContent = TestButton.Content as string ?? "Проверить уведомление";
        TestButton.IsEnabled = false;
        TestButton.Content = "Проверяю…";
        try
        {
            var (ok, message) = await TelegramServerClient.NotifyAsync(_settings,
                "MMChecker: тестовое сообщение. Так будут приходить уведомления о найденных матчах.", cts.Token);

            if (ok) _notifier.Show("Telegram", "Тестовое сообщение доставлено.", 4000);
            else
            {
                _notifier.Show("Telegram", message, 6000);
                // Если сервер сказал «код не найден» — значит его отвязали в боте;
                // синхронизируем локальный статус сразу.
                _ = VerifyConnectionWithServerAsync();
            }
        }
        catch (OperationCanceledException)
        {
            _notifier.Show("Telegram", $"Сервер не ответил за {NetworkTimeout.TotalSeconds:0} секунд. Проверьте подключение к интернету.", 6000);
        }
        finally
        {
            TestButton.IsEnabled = true;
            TestButton.Content = originalContent;
        }
    }

    private void SetResult(string text, WpfColor color)
    {
        Dispatcher.BeginInvoke(() =>
        {
            ResultLabel.Text = text;
            ResultLabel.Foreground = new SolidColorBrush(color);
        });
    }

    // ---------- настройки: поведение ----------

    private void OnAutostartChanged(object sender, RoutedEventArgs e)
    {
        _settings.AutostartEnabled = AutostartCheck.IsChecked == true;
        AutostartManager.Apply(_settings);
        SettingsStore.Save(_settings);
    }

    private void OnCloseBehaviorChanged(object sender, RoutedEventArgs e)
    {
        if (TrayRadio.IsChecked != true && ExitRadio.IsChecked != true) return; // срабатывает дважды при переключении
        _settings.MinimizeToTray = TrayRadio.IsChecked == true;
        SettingsStore.Save(_settings);
    }

    // ---------- жизненный цикл ----------

    private void OnCloseClicked(object sender, RoutedEventArgs e)
    {
        if (_settings.MinimizeToTray) Hide();
        else ExitApp();
    }

    /// <summary>Escape — то же действие, что и кнопка закрытия: свернуть в трей или выйти.</summary>
    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape) OnCloseClicked(sender, new RoutedEventArgs());
    }

    private void ShowFromTray()
    {
        Show();
        Activate();
    }

    private void ExitApp()
    {
        _allowExit = true;
        Close();
    }

    protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
    {
        if (!_allowExit && _settings.MinimizeToTray)
        {
            e.Cancel = true;
            Hide();
            return;
        }

        _monitor.Dispose();
        _revertTimer.Stop();
        _linkCheckTimer.Stop();
        _trayIcon.Dispose();
        base.OnClosing(e);
    }
}