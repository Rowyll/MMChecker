using System.Drawing;

namespace LocalGameNotifier;

public class MainForm : Form
{
    // Палитра: тёмная с мягкими акцентами.
    private static readonly Color Bg = Color.FromArgb(20, 22, 27);
    private static readonly Color CardBg = Color.FromArgb(29, 33, 41);
    private static readonly Color TextPrimary = Color.FromArgb(236, 238, 240);
    private static readonly Color TextSecondary = Color.FromArgb(139, 144, 150);
    private static readonly Color Accent = TrayIconFactory.Accent;
    private static readonly Color Success = Color.FromArgb(63, 178, 127);
    private static readonly Color IdleDot = Color.FromArgb(107, 112, 117);

    private const int Pad = 24;
    private const int ContentWidth = 432;
    private const int HeaderHeight = 96;

    // Высота окна и положение подвала: секция «Игра» появляется только когда обнаружена игра.
    // Запас снизу рассчитан на две строки текста подвала.
    private const int CollapsedClientHeight = 270;
    private const int ExpandedClientHeight = 370;
    private const int CollapsedFooterY = 220;
    private const int ExpandedFooterY = 320;

    private readonly AppSettings _settings;
    private readonly GameMonitor _monitor;
    private readonly NotifyIcon _trayIcon;
    private readonly Notifier _notifier;
    private readonly Icon _appIcon;

    private StatusButton _statusButton = null!;
    private ToolTip _toolTip = null!;
    private Label _statusTitle = null!;
    private Label _statusSubtitle = null!;
    private Label _gameSectionLabel = null!;
    private RoundedPanel _gamePanel = null!;
    private Label _gameStateLabel = null!;
    private Label _footerLabel = null!;
    private readonly List<GameEntry> _games;
    private readonly System.Windows.Forms.Timer _revertTimer;

    private bool _allowExit;

    public MainForm(AppSettings settings)
    {
        _settings = settings;

        Text = "Local Game Notifier";
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = Bg;
        ClientSize = new Size(ContentWidth + Pad * 2, CollapsedClientHeight);

        _appIcon = TrayIconFactory.Create();
        Icon = _appIcon;

        // Список игр подгружается автоматически из games.json.
        _games = GameCatalog.Load();

        BuildUi();

        // Значок в системном трее.
        var menu = new ContextMenuStrip { BackColor = CardBg, ForeColor = TextPrimary };
        menu.Items.Add("Открыть Local Game Notifier", null, (_, _) => ShowFromTray());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Выход", null, (_, _) => ExitApp());

        _trayIcon = new NotifyIcon
        {
            Icon = _appIcon,
            Visible = true,
            Text = "Local Game Notifier — ожидание игры",
            ContextMenuStrip = menu
        };
        _trayIcon.DoubleClick += (_, _) => ShowFromTray();

        _notifier = new Notifier(_trayIcon, () => _settings.SoundEnabled);

        _monitor = new GameMonitor(_games);

        // Таймер: через 90 секунд статус «Матч найден» возвращается к «Игра запущена».
        _revertTimer = new System.Windows.Forms.Timer { Interval = 90_000 };
        _revertTimer.Tick += (_, _) =>
        {
            _revertTimer.Stop();
            if (_monitor.GameIsRunning) SetStatus(Accent, $"{_currentGame} запущена", GameRunningSubtitle);
        };
        _monitor.GameStarted += OnGameStarted;
        _monitor.GameStopped += OnGameStopped;
        _monitor.MatchFound += OnMatchFound;

        if (_settings.TrackingEnabled) _monitor.Start();
        UpdateStatusForCurrentState();
        UpdateFooter();
    }

    private const string GameRunningSubtitle = "Отслеживание активно — ждём сигнал о матче.";
    private const string WaitingSubtitle = "Приложение активно. Уведомление придёт при поиске матча.";

    private string _currentGame = "";

    // ---------- построение интерфейса ----------

    private void BuildUi()
    {
        // Шапка с градиентом и кнопкой меню «три точки».
        var header = new HeaderBand
        {
            Title = "Local Game Notifier",
            Subtitle = "Уведомления о найденных матчах в играх"
        };
        header.MenuClicked += (_, _) => ShowMainMenu(header);
        Controls.Add(header);

        int y = HeaderHeight + 20;

        // Карточка статуса.
        var statusCard = new RoundedPanel
        {
            Location = new Point(Pad, y),
            Size = new Size(ContentWidth, 76),
            BackColor = CardBg
        };

        // Кнопка статуса: жёлтый «!» / зелёный «пуск» / красный «стоп».
        _toolTip = new ToolTip { AutomaticDelay = 300 };
        _statusButton = new StatusButton { Location = new Point(18, 18) };
        _statusButton.Clicked += (_, _) => OnStatusButtonClick();
        statusCard.Controls.Add(_statusButton);

        _statusTitle = MakeLabel("Ожидание запуска игры", new Font("Segoe UI Semibold", 10.5F), TextPrimary, 72, 16);
        _statusSubtitle = MakeLabel("", new Font("Segoe UI", 9F), TextSecondary, 72, 42);
        _statusSubtitle.MaximumSize = new Size(ContentWidth - 70, 0);
        statusCard.Controls.Add(_statusTitle);
        statusCard.Controls.Add(_statusSubtitle);

        Controls.Add(statusCard);
        y += 76 + 28;

        // Секция «Игра» — скрыта, пока программа не обнаружит запущенную игру.
        _gameSectionLabel = MakeSectionLabel("ИГРА", Pad, y);
        _gameSectionLabel.Visible = false;
        Controls.Add(_gameSectionLabel);
        y += 24;

        _gamePanel = new RoundedPanel { Location = new Point(Pad, y), Size = new Size(ContentWidth, 52), BackColor = CardBg, Visible = false };
        string gameNames = _games.Count > 0
            ? string.Join(", ", _games.Select(g => g.Name))
            : "список пуст";
        var gamesLabel = MakeLabel($"Отслеживаются игры: {gameNames}", new Font("Segoe UI", 9.5F), TextPrimary, 16, 17);
        _gamePanel.Controls.Add(gamesLabel);

        _gameStateLabel = MakeLabel("не запущена", new Font("Segoe UI", 9F), TextSecondary, 0, 17);
        _gameStateLabel.AutoSize = true;
        _gameStateLabel.Anchor = AnchorStyles.Top | AnchorStyles.Right;
        _gamePanel.Controls.Add(_gameStateLabel);
        LayoutGameStateLabel(_gamePanel);

        Controls.Add(_gamePanel);
        y += 52 + 24;

        // Подвал: состояние Telegram. Приподнимается, когда секция «Игра» скрыта.
        _footerLabel = MakeLabel("", new Font("Segoe UI", 8.75F), TextSecondary, Pad, CollapsedFooterY);
        _footerLabel.MaximumSize = new Size(ContentWidth, 0);
        Controls.Add(_footerLabel);
    }

    /// <summary>Показывает/скрывает секцию «Игра» и подстраивает высоту окна.</summary>
    private void SetGameSectionVisible(bool visible)
    {
        if (_gameSectionLabel == null || _gamePanel == null) return;
        _gameSectionLabel.Visible = visible;
        _gamePanel.Visible = visible;
        _footerLabel.Top = visible ? ExpandedFooterY : CollapsedFooterY;
        ClientSize = new Size(ClientSize.Width, visible ? ExpandedClientHeight : CollapsedClientHeight);
    }

    private void ShowMainMenu(Control anchor)
    {
        var menu = new ContextMenuStrip { BackColor = CardBg, ForeColor = TextPrimary };

        var settingsItem = new ToolStripMenuItem("Настройки");
        settingsItem.Click += (_, _) => OpenSettings();
        menu.Items.Add(settingsItem);

        menu.Items.Add(new ToolStripSeparator());

        var testItem = new ToolStripMenuItem("Проверить уведомление в Telegram");
        testItem.Click += async (_, _) => await SendTestAsync();
        menu.Items.Add(testItem);

        menu.Items.Add(new ToolStripSeparator());

        var exitItem = new ToolStripMenuItem("Выход");
        exitItem.Click += (_, _) => ExitApp();
        menu.Items.Add(exitItem);

        menu.Show(anchor, new Point(0, anchor.Height - 8));
    }

    private void OpenSettings()
    {
        using var form = new SettingsForm(_settings, () => { UpdateFooter(); UpdateStatusForCurrentState(); });
        form.ShowDialog(this);
    }

    private async Task SendTestAsync()
    {
        _notifier.Show("Local Game Notifier", "Отправляю тестовое сообщение в Telegram…");
        var (ok, message) = await TelegramServerClient.NotifyAsync(_settings,
            "Local Game Notifier: тестовое сообщение. Так будут приходить уведомления о найденных матчах.");

        if (ok)
        {
            UpdateFooter();
            _notifier.Show("Telegram", "Тестовое сообщение доставлено.", 4000);
        }
        else
        {
            UpdateFooter();
            _notifier.Show("Telegram", message, 6000);
        }
    }

    private void LayoutGameStateLabel(Panel parent)
    {
        _gameStateLabel.Left = parent.Width - _gameStateLabel.PreferredWidth - 16;
    }

    private Label MakeLabel(string text, Font font, Color color, int x, int y)
    {
        return new Label
        {
            Text = text,
            Font = font,
            ForeColor = color,
            BackColor = Color.Transparent,
            AutoSize = true,
            Location = new Point(x, y)
        };
    }

    private Label MakeSectionLabel(string text, int x, int y)
    {
        return MakeLabel(text, new Font("Segoe UI", 8.25F), TextSecondary, x + 2, y);
    }

    // ---------- состояние и события ----------

    /// <summary>Клик по кнопке статуса: жёлтый «!» открывает настройки, зелёный/красный переключает отслеживание.</summary>
    private void OnStatusButtonClick()
    {
        if (!IsTelegramReady())
        {
            OpenSettings();
            return;
        }

        _settings.TrackingEnabled = !_settings.TrackingEnabled;
        SettingsStore.Save(_settings);

        if (_settings.TrackingEnabled)
            _monitor.Start();
        else
            _monitor.Stop();

        UpdateStatusForCurrentState();
    }

    private bool IsTelegramReady() =>
        !string.IsNullOrWhiteSpace(_settings.LinkedCode) &&
        (!string.IsNullOrWhiteSpace(_settings.ServerUrl) || ServerConfig.DefaultUrl.Length > 0);

    private void OnGameStarted(string game)
    {
        _currentGame = game;
        SetGameSectionVisible(true);
        SetStatus(Accent, $"{game} запущена", GameRunningSubtitle);
        _gameStateLabel.Text = "запущена";
        _gameStateLabel.ForeColor = Accent;
    }

    private void OnGameStopped()
    {
        _revertTimer.Stop();
        SetGameSectionVisible(false);
        SetStatus(IdleDot, "Ожидание запуска игры", WaitingSubtitle);
        _gameStateLabel.Text = "не запущена";
        _gameStateLabel.ForeColor = TextSecondary;
    }

    private void OnMatchFound(string game)
    {
        SetStatus(Success, "Матч найден", $"Время: {DateTime.Now:HH:mm:ss}");
        _revertTimer.Start();
        _notifier.Show(game, "Матч найден! Возвращайтесь в игру.");

        // Отправка в Telegram не блокирует интерфейс.
        string time = DateTime.Now.ToString("HH:mm:ss");
        _ = Task.Run(async () =>
        {
            try
            {
                var (ok, message) = await TelegramServerClient.NotifyAsync(_settings,
                    $"{game} — матч найден! ({time})\nВозвращайтесь в игру.");
                if (!ok) UpdateFooter($"Telegram: ошибка отправки — {message}");
            }
            catch
            {
                // Сеть может быть недоступна — статус покажет подвал.
            }
        });
    }

    private void UpdateStatusForCurrentState()
    {
        UpdateStatusButton();

        if (!_settings.TrackingEnabled)
        {
            SetStatus(IdleDot, "Отслеживание выключено", "Нажмите кнопку запуска, чтобы включить отслеживание.");
            _gameStateLabel.Text = "выключено";
            _gameStateLabel.ForeColor = TextSecondary;
        }
        else if (_monitor.GameIsRunning)
        {
            SetStatus(Accent, $"{_currentGame} запущена", GameRunningSubtitle);
            _gameStateLabel.Text = "запущена";
            _gameStateLabel.ForeColor = Accent;
        }
        else
        {
            SetStatus(IdleDot, "Ожидание запуска игры", WaitingSubtitle);
            _gameStateLabel.Text = "не запущена";
            _gameStateLabel.ForeColor = TextSecondary;
        }
    }

    /// <summary>Состояние круглой кнопки статуса и подсказка при наведении.</summary>
    private void UpdateStatusButton()
    {
        if (InvokeRequired) { BeginInvoke(() => UpdateStatusButton()); return; }

        StatusButtonState state;
        string tooltip;

        if (!IsTelegramReady())
        {
            state = StatusButtonState.Warning;
            tooltip = "Бот не настроен";
        }
        else if (_settings.TrackingEnabled)
        {
            state = StatusButtonState.Stop;
            tooltip = "Отслеживание активно — нажмите, чтобы остановить";
        }
        else
        {
            state = StatusButtonState.Play;
            tooltip = "Нажмите, чтобы начать отслеживание";
        }

        _statusButton.State = state;
        _toolTip.SetToolTip(_statusButton, tooltip);
    }

    private void UpdateFooter(string? overrideText = null)
    {
        if (InvokeRequired) { BeginInvoke(() => UpdateFooter(overrideText)); return; }

        string text = overrideText ?? (!string.IsNullOrWhiteSpace(_settings.LinkedCode)
            ? $"Telegram: подключено — номер №{_settings.LinkedCode}. Уведомления о матчах будут приходить в Telegram."
            : "Telegram: не подключено. Откройте бота, отправьте ему любое сообщение и введите полученный номер подключения в настройках.");

        _footerLabel.Text = text;
    }

    private void SetStatus(Color dotColor, string title, string subtitle)
    {
        if (InvokeRequired) { BeginInvoke(() => SetStatus(dotColor, title, subtitle)); return; }

        _statusTitle.ForeColor = dotColor == IdleDot ? TextPrimary : dotColor;
        _statusTitle.Text = title;
        _statusSubtitle.Text = subtitle;
        UpdateTrayTooltip(title);
    }

    private void UpdateTrayTooltip(string state)
    {
        string text = $"Local Game Notifier — {state}";
        if (text.Length > 127) text = text[..127];
        _trayIcon.Text = text;
    }

    // ---------- трей и жизненный цикл ----------

    private void ShowFromTray()
    {
        Show();
        WindowState = FormWindowState.Normal;
        Activate();
    }

    private void ExitApp()
    {
        _allowExit = true;
        Application.Exit();
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (!_allowExit && _settings.MinimizeToTray)
        {
            e.Cancel = true;
            Hide();
            return;
        }

        _monitor.Dispose();
        _revertTimer.Dispose();
        _trayIcon.Visible = false;
        _trayIcon.Dispose();
        base.OnFormClosing(e);
    }
}