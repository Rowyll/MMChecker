using System.Drawing;

namespace LocalGameNotifier;

/// <summary>Отдельное окно настроек, открывается из меню «⋮».</summary>
public class SettingsForm : Form
{
    private static readonly Color Bg = Color.FromArgb(20, 22, 27);
    private static readonly Color TextPrimary = Color.FromArgb(236, 238, 240);
    private static readonly Color TextSecondary = Color.FromArgb(139, 144, 150);
    private static readonly Color InputBg = Color.FromArgb(29, 33, 41);
    private static readonly Color Accent = TrayIconFactory.Accent;
    private static readonly Color Success = Color.FromArgb(63, 178, 127);
    private static readonly Color Error = Color.FromArgb(224, 108, 108);

    private const int Pad = 28;
    private const int ContentWidth = 424;

    private readonly AppSettings _settings;
    private readonly Action _onSaved;

    private Label _connectionLabel = null!;
    private TextBox _codeBox = null!;
    private FlatButton _connectButton = null!;
    private FlatButton _disconnectButton = null!;
    private Label _resultLabel = null!;

    public SettingsForm(AppSettings settings, Action onSaved)
    {
        _settings = settings;
        _onSaved = onSaved;

        Text = "Настройки — Local Game Notifier";
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        MinimizeBox = false;
        ShowInTaskbar = false;
        StartPosition = FormStartPosition.CenterParent;
        BackColor = Bg;
        ClientSize = new Size(ContentWidth + Pad * 2, 560);

        BuildUi();
        RefreshConnectionStatus();
    }

    private void BuildUi()
    {
        int y = 28;

        Controls.Add(MakeLabel("Настройки", new Font("Segoe UI Semibold", 14F), TextPrimary, Pad, y));
        y += 56;

        // ---------- Telegram ----------
        Controls.Add(MakeSectionLabel("TELEGRAM", Pad, y));
        y += 26;

        var tgPanel = new RoundedPanel
        {
            Location = new Point(Pad, y),
            Size = new Size(ContentWidth, 230)
        };

        // Статус подключения.
        _connectionLabel = MakeLabel("", new Font("Segoe UI Semibold", 10F), TextSecondary, 18, 16);
        tgPanel.Controls.Add(_connectionLabel);

        // Номер подключения.
        tgPanel.Controls.Add(MakeLabel("Номер подключения", new Font("Segoe UI", 9F), TextSecondary, 18, 52));

        _codeBox = MakeInput(18, 72, 160);
        _codeBox.MaxLength = 6;
        tgPanel.Controls.Add(_codeBox);

        _connectButton = new AccentButton("Подключить") { Location = new Point(194, 70), Size = new Size(110, 36) };
        _connectButton.Click += async (_, _) => await ConnectAsync();
        tgPanel.Controls.Add(_connectButton);

        _disconnectButton = new FlatButton("Отключить", Color.FromArgb(46, 52, 63), Color.FromArgb(58, 65, 79))
        {
            Location = new Point(310, 70),
            Size = new Size(78, 36)
        };
        _disconnectButton.Click += (_, _) => Disconnect();
        tgPanel.Controls.Add(_disconnectButton);

        var hint = MakeLabel(
            "Чтобы получить номер, откройте бота в Telegram и отправьте ему любое сообщение — бот пришлёт ваш уникальный номер подключения.",
            new Font("Segoe UI", 8.25F), TextSecondary, 18, 120);
        hint.MaximumSize = new Size(ContentWidth - 36, 0);
        tgPanel.Controls.Add(hint);

        // Строка с сервером уведомлений пользователю не показывается —
        // адрес центрального сервера задан в ServerConfig по умолчанию.
        _resultLabel = MakeLabel("", new Font("Segoe UI", 8.5F), TextSecondary, 18, 176);
        _resultLabel.MaximumSize = new Size(ContentWidth - 36, 0);
        tgPanel.Controls.Add(_resultLabel);

        Controls.Add(tgPanel);
        y += 230 + 28;

        // ---------- Поведение ----------
        Controls.Add(MakeSectionLabel("ПОВЕДЕНИЕ", Pad, y));
        y += 26;

        var behaviorPanel = new RoundedPanel { Location = new Point(Pad, y), Size = new Size(ContentWidth, 150) };

        var autostartCheck = new FlatCheckBox
        {
            Caption = "Автозапуск при входе в Windows",
            IsChecked = _settings.AutostartEnabled,
            Location = new Point(18, 12),
            Width = ContentWidth - 36
        };
        autostartCheck.Toggled += (_, _) =>
        {
            _settings.AutostartEnabled = autostartCheck.IsChecked;
            AutostartManager.Apply(_settings);
            SettingsStore.Save(_settings);
        };

        // Поведение при закрытии окна на крестик: трей или полный выход.
        var trayRadio = new FlatRadio
        {
            Caption = "Программа остаётся в трее",
            IsChecked = _settings.MinimizeToTray,
            Location = new Point(18, 52),
            Width = ContentWidth - 36
        };
        var exitRadio = new FlatRadio
        {
            Caption = "Программа закрывается полностью",
            IsChecked = !_settings.MinimizeToTray,
            Location = new Point(18, 82),
            Width = ContentWidth - 36
        };
        trayRadio.CheckedChanged += (_, _) =>
        {
            _settings.MinimizeToTray = true;
            SettingsStore.Save(_settings);
            exitRadio.IsChecked = false;
        };
        exitRadio.CheckedChanged += (_, _) =>
        {
            _settings.MinimizeToTray = false;
            SettingsStore.Save(_settings);
            trayRadio.IsChecked = false;
        };

        var soundCheck = new FlatCheckBox
        {
            Caption = "Звук уведомления на компьютере",
            IsChecked = _settings.SoundEnabled,
            Location = new Point(18, 114),
            Width = ContentWidth - 36
        };
        soundCheck.Toggled += (_, _) => SettingsStore.Save(_settings);

        behaviorPanel.Controls.Add(autostartCheck);
        behaviorPanel.Controls.Add(trayRadio);
        behaviorPanel.Controls.Add(exitRadio);
        behaviorPanel.Controls.Add(soundCheck);

        Controls.Add(behaviorPanel);

        AcceptButton = _connectButton;
    }

    // ---------- подключение по номеру ----------

    private async Task ConnectAsync()
    {
        string code = _codeBox.Text.Trim();
        if (code.Length != 6 || !code.All(char.IsDigit))
        {
            SetResult("Номер подключения — это шесть цифр.", Error);
            return;
        }

        var (ok, message) = await TelegramServerClient.CheckCodeAsync(_settings, code);
        if (!ok)
        {
            SetResult(message, Error);
            return;
        }

        _settings.LinkedCode = code;
        SettingsStore.Save(_settings);
        _onSaved();
        RefreshConnectionStatus();

        SetResult("Номер подтверждён сервером. Отправляю подтверждение…", TextSecondary);
        var (sentOk, sentMessage) = await TelegramServerClient.NotifyAsync(_settings,
            "Local Game Notifier: подключение установлено.\nУведомления о найденных матчах будут приходить в этот чат.");

        if (sentOk)
            SetResult("Подключено. Тестовое сообщение отправлено.", Success);
        else
            SetResult($"Номер принят, но сообщение не доставлено: {sentMessage}", Error);
    }

    private void Disconnect()
    {
        _settings.LinkedCode = "";
        SettingsStore.Save(_settings);
        _onSaved();
        RefreshConnectionStatus();
        SetResult("Telegram отключён в приложении. Чтобы отвязать номер и на сервере, отправьте боту команду /unlink.", TextSecondary);
    }

    private void RefreshConnectionStatus()
    {
        if (InvokeRequired) { BeginInvoke(RefreshConnectionStatus); return; }

        bool connected = !string.IsNullOrWhiteSpace(_settings.LinkedCode);
        _connectionLabel.Text = connected
            ? $"Подключено — номер №{_settings.LinkedCode}"
            : "Не подключено";
        _connectionLabel.ForeColor = connected ? Success : TextSecondary;

        _disconnectButton.Enabled = connected;
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        SettingsStore.Save(_settings);
        base.OnFormClosing(e);
    }

    private void SetResult(string text, Color color)
    {
        if (InvokeRequired) { BeginInvoke(() => SetResult(text, color)); return; }
        _resultLabel.Text = text;
        _resultLabel.ForeColor = color;
    }

    // ---------- элементы интерфейса ----------

    private TextBox MakeInput(int x, int y, int width)
    {
        return new TextBox
        {
            Location = new Point(x, y),
            Width = width,
            Font = new Font("Segoe UI", 9.5F),
            BackColor = InputBg,
            ForeColor = TextPrimary,
            BorderStyle = BorderStyle.FixedSingle
        };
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
}