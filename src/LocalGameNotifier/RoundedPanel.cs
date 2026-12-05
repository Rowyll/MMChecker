using System.Drawing;
using System.Drawing.Drawing2D;

namespace LocalGameNotifier;

/// <summary>Панель со скруглёнными углами и тонкой рамкой.</summary>
public class RoundedPanel : Panel
{
    public int Radius { get; set; } = 14;
    public bool DrawBorder { get; set; } = true;
    public Color BorderColor { get; set; } = Color.FromArgb(42, 47, 58);

    public RoundedPanel()
    {
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
            | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;

        // Углы закрашиваем цветом фона формы, чтобы панель выглядела скруглённой.
        Color cornerColor = Parent?.BackColor ?? BackColor;
        using (var cornerBrush = new SolidBrush(cornerColor))
            g.FillRectangle(cornerBrush, ClientRectangle);

        var rect = new Rectangle(0, 0, Width - 1, Height - 1);
        using (var path = RoundedRect(rect, Radius))
        using (var fill = new SolidBrush(BackColor))
        {
            g.FillPath(fill, path);
            if (DrawBorder)
            {
                using var pen = new Pen(BorderColor);
                g.DrawPath(pen, path);
            }
        }
    }

    private static GraphicsPath RoundedRect(Rectangle r, int radius)
    {
        int d = radius * 2;
        var path = new GraphicsPath();
        path.AddArc(r.X, r.Y, d, d, 180, 90);
        path.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        path.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        path.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }
}

/// <summary>Шапка окна: градиентная полоса с заголовком и кнопкой меню «три точки».</summary>
public class HeaderBand : Control
{
    private static readonly Color GradientTop = Color.FromArgb(39, 44, 58);
    private static readonly Color GradientBottom = Color.FromArgb(20, 22, 27);

    public string Title { get; set; } = "";
    public string Subtitle { get; set; } = "";

    /// <summary>Вызывается при нажатии на кнопку «три точки».</summary>
    public event EventHandler? MenuClicked;

    private Rectangle _menuRect;

    public HeaderBand()
    {
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
            | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
        Height = 96;
        Dock = DockStyle.Top;
        Cursor = Cursors.Default;
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;

        using (var brush = new LinearGradientBrush(ClientRectangle, GradientTop, GradientBottom, LinearGradientMode.Vertical))
            g.FillRectangle(brush, ClientRectangle);

        using var titleFont = new Font("Segoe UI Semibold", 15F);
        using var subtitleFont = new Font("Segoe UI", 9.75F);

        g.DrawString(Title, titleFont, Brushes.White, 28, 22);
        g.DrawString(Subtitle, subtitleFont, new SolidBrush(Color.FromArgb(154, 160, 172)), 28, 52);

        // Кнопка «три точки» справа.
        int dotSize = 4;
        int gap = 5;
        int dotsWidth = dotSize;
        int startX = Width - 46;
        int startY = (Height - (dotSize * 3 + gap * 2)) / 2;

        using var dotsBrush = new SolidBrush(Color.FromArgb(170, 176, 188));
        for (int i = 0; i < 3; i++)
            g.FillEllipse(dotsBrush, startX, startY + i * (dotSize + gap), dotSize, dotSize);

        _menuRect = new Rectangle(startX - 12, startY - 10, dotsWidth + 24, dotSize * 3 + gap * 2 + 20);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);
        if (e.Button == MouseButtons.Left && _menuRect.Contains(e.Location))
            MenuClicked?.Invoke(this, EventArgs.Empty);
    }
}