using System.Drawing.Drawing2D;

namespace LocalGameNotifier;

/// <summary>Плоская радиокнопка с отрисовкой вручную — согласована с тёмной темой.</summary>
public class FlatRadio : Control
{
    private bool _checked;

    public string Caption { get; set; } = "";

    /// <summary>Срабатывает только при клике пользователя (не при программной установке).</summary>
    public event EventHandler? CheckedChanged;

    public bool IsChecked
    {
        get => _checked;
        set
        {
            if (_checked != value)
            {
                _checked = value;
                Invalidate();
            }
        }
    }

    public FlatRadio()
    {
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
                 | ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor, true);
        Cursor = Cursors.Hand;
        Font = new Font("Segoe UI", 9.75F);
        ForeColor = Color.FromArgb(236, 238, 240);
        BackColor = Color.Transparent;
        Height = 26;
    }

    protected override void OnMouseClick(MouseEventArgs e)
    {
        base.OnMouseClick(e);
        if (Enabled && e.Button == MouseButtons.Left && !_checked)
        {
            _checked = true;
            Invalidate();
            CheckedChanged?.Invoke(this, EventArgs.Empty);
        }
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;

        int circleSize = 16;
        int circleY = (Height - circleSize) / 2;
        var circleRect = new Rectangle(0, circleY, circleSize, circleSize);

        Color textColor = Enabled ? ForeColor : Color.FromArgb(139, 144, 150);
        Color accent = TrayIconFactory.Accent;

        using (var borderPen = new Pen(_checked ? accent : Color.FromArgb(64, 68, 74), _checked ? 2f : 1.4f))
            g.DrawEllipse(borderPen, circleRect);

        if (_checked)
        {
            using var dotBrush = new SolidBrush(accent);
            int dotSize = 8;
            g.FillEllipse(dotBrush,
                circleRect.X + (circleSize - dotSize) / 2,
                circleRect.Y + (circleSize - dotSize) / 2,
                dotSize, dotSize);
        }

        TextRenderer.DrawText(g, Caption, Font,
            new Rectangle(circleSize + 10, 0, Width - circleSize - 10, Height),
            textColor, TextFormatFlags.VerticalCenter | TextFormatFlags.Left);
    }
}