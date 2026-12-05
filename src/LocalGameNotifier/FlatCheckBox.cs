using System.Drawing.Drawing2D;

namespace LocalGameNotifier;

/// <summary>Плоский чекбокс с отрисовкой вручную — согласован с тёмной темой.</summary>
public class FlatCheckBox : Control
{
    private bool _checked;

    public string Caption { get; set; } = "";

    public event EventHandler? Toggled;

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

    public FlatCheckBox()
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
        if (Enabled && e.Button == MouseButtons.Left)
        {
            _checked = !_checked;
            Invalidate();
            Toggled?.Invoke(this, EventArgs.Empty);
        }
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;

        int boxSize = 18;
        int boxY = (Height - boxSize) / 2;
        var boxRect = new Rectangle(0, boxY, boxSize, boxSize);

        Color textColor = Enabled ? ForeColor : Color.FromArgb(139, 144, 150);

        using (var borderPen = new Pen(_checked ? TrayIconFactory.Accent : Color.FromArgb(64, 68, 74)))
        using (var fillBrush = new SolidBrush(_checked ? TrayIconFactory.Accent : Color.Transparent))
        {
            g.FillRectangle(fillBrush, boxRect);
            g.DrawRectangle(borderPen, boxRect);
        }

        if (_checked)
        {
            // Галочка.
            using var checkPen = new Pen(Color.White, 2f)
            {
                StartCap = LineCap.Round,
                EndCap = LineCap.Round,
                LineJoin = LineJoin.Round
            };
            g.DrawLines(checkPen, new[]
            {
                new Point(boxRect.X + 4, boxRect.Y + 9),
                new Point(boxRect.X + 8, boxRect.Y + 13),
                new Point(boxRect.X + 14, boxRect.Y + 5)
            });
        }

        TextRenderer.DrawText(g, Caption, Font,
            new Rectangle(boxSize + 10, 0, Width - boxSize - 10, Height),
            textColor, TextFormatFlags.VerticalCenter | TextFormatFlags.Left);
    }
}