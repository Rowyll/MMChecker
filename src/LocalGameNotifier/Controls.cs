using System.Drawing;

namespace LocalGameNotifier;

/// <summary>Плоская кнопка с аккуратным наведением.</summary>
public class FlatButton : Button
{
    private readonly Color _normalColor;
    private readonly Color _hoverColor;

    public FlatButton(string text, Color normalColor, Color hoverColor)
    {
        Text = text;
        _normalColor = normalColor;
        _hoverColor = hoverColor;

        FlatStyle = FlatStyle.Flat;
        FlatAppearance.BorderSize = 0;
        BackColor = normalColor;
        ForeColor = Color.FromArgb(236, 238, 240);
        Font = new Font("Segoe UI", 9.75F);
        Cursor = Cursors.Hand;

        MouseEnter += (_, _) => BackColor = _hoverColor;
        MouseLeave += (_, _) => BackColor = _normalColor;
    }
}

/// <summary>Кнопка акцентного цвета (для основного действия).</summary>
public class AccentButton : FlatButton
{
    public AccentButton(string text)
        : base(text, TrayIconFactory.Accent, Color.FromArgb(112, 141, 251))
    {
        ForeColor = Color.White;
    }
}

/// <summary>Плоская цветная точка статуса.</summary>
public class StatusDot : Panel
{
    public Color DotColor { get; set; } = Color.FromArgb(107, 112, 117);

    public StatusDot()
    {
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
                 | ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor, true);
        Size = new Size(14, 14);
        BackColor = Color.Transparent;
    }

    public void SetColor(Color color)
    {
        DotColor = color;
        Invalidate();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
        using var brush = new SolidBrush(DotColor);
        g.FillEllipse(brush, 1, 1, Width - 2, Height - 2);
    }
}