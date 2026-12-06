using System.Drawing;

namespace MMChecker;

/// <summary>Программно рисует плоскую иконку приложения (без эмодзи и градиентов).</summary>
public static class TrayIconFactory
{
    public static readonly Color Accent = Color.FromArgb(91, 124, 250);

    public static Icon Create()
    {
        // Основной вариант — встроенная иконка приложения (app.ico): единый стиль с exe.
        try
        {
            using var stream = typeof(TrayIconFactory).Assembly.GetManifestResourceStream("MMChecker.app.ico");
            if (stream != null) return new Icon(stream);
        }
        catch
        {
            // При любой проблеме — рисуем программно, как раньше.
        }

        using var bitmap = new Bitmap(32, 32);
        using (var g = Graphics.FromImage(bitmap))
        {
            g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            g.Clear(Color.Transparent);

            // Скруглённый квадрат акцентного цвета.
            using var path = RoundedRect(new Rectangle(1, 1, 30, 30), radius: 8);
            using (var brush = new SolidBrush(Accent))
                g.FillPath(brush, path);

            // Белая точка-центр — лаконичный знак уведомления.
            using var dot = new SolidBrush(Color.White);
            g.FillEllipse(dot, 10f, 10f, 12f, 12f);
        }

        IntPtr hIcon = bitmap.GetHicon();
        try
        {
            using var temp = Icon.FromHandle(hIcon);
            return (Icon)temp.Clone(); // копия переживёт уничтожение дескриптора
        }
        finally
        {
            NativeMethods.DestroyIcon(hIcon);
        }
    }

    private static System.Drawing.Drawing2D.GraphicsPath RoundedRect(Rectangle bounds, int radius)
    {
        int d = radius * 2;
        var path = new System.Drawing.Drawing2D.GraphicsPath();
        path.AddArc(bounds.X, bounds.Y, d, d, 180, 90);
        path.AddArc(bounds.Right - d, bounds.Y, d, d, 270, 90);
        path.AddArc(bounds.Right - d, bounds.Bottom - d, d, d, 0, 90);
        path.AddArc(bounds.X, bounds.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }
}