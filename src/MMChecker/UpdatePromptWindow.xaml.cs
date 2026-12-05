using System.Windows;

namespace MMChecker;

/// <summary>
/// Окно-предложение установить обновление. Три варианта ответа:
/// установить, пропустить этот раз, больше не предлагать эту версию.
/// </summary>
public partial class UpdatePromptWindow : Window
{
    public enum Choice { Install, SkipOnce, NeverForThisVersion }

    private Choice _choice = Choice.SkipOnce;

    public UpdatePromptWindow(string newTag, Version current)
    {
        InitializeComponent();
        VersionText.Text = $"Вышла версия {newTag.TrimStart('v', 'V')} (сейчас установлена {current}). " +
                           "Установить обновление? Приложение закроется, обновится и откроется заново.";
    }

    public Choice Result => _choice;

    private void OnYesClicked(object sender, RoutedEventArgs e)
    {
        _choice = Choice.Install;
        Close();
    }

    private void OnNoClicked(object sender, RoutedEventArgs e)
    {
        _choice = Choice.SkipOnce;
        Close();
    }

    private void OnNeverClicked(object sender, RoutedEventArgs e)
    {
        _choice = Choice.NeverForThisVersion;
        Close();
    }
}