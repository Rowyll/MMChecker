using System.Drawing.Drawing2D;

namespace LocalGameNotifier;

public enum StatusButtonState
{
    /// <summary>Жёлтый восклицательный знак — бот не настроен.</summary>
    Warning,
    /// <summary>Зелёный треугольник «пуск» — готово к запуску отслеживания.</summary>
    Play,
    /// <summary>Красный квадрат «стоп» — отслеживание активно.</summary>
    Stop
}

/// <summary>
/// Круглая кнопка статуса в виде медиа-элемента: значок в круглом кольце
/// того же цвета с мягким свечением. Состояния: предупреждение, пуск, стоп.
/// </summary>
public class StatusButton : Control
{
    private static readonly Color WarningColor = Color.FromArgb(235, 173, 61);
    private static readonly Color PlayColor = Color.FromArgb(63, 178, 127);
    private static readonly Color StopColor = Color.FromArgb(224, 108, 108);

    private StatusButtonState _state = StatusButtonState.Warning;
    private bool _hover;

    public event EventHandler? Clicked;

    public StatusButton()
    {
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
                 | ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor, true);
        Size = new Size(40, 40);
        BackColor = Color.Transparent;
        Cursor = Cursors.Hand;

        MouseEnter += (_, _) => { _hover = true; Invalidate(); };
        MouseLeave += (_, _) => { _hover = false; Invalidate(); };
    }

    public StatusButtonState State
    {
        get => _state;
        set
        {
            if (_state != value)
            {
                _state = value;
                Invalidate();
            }
        }
    }

    public Color CurrentColor => _state switch
    {
        StatusButtonState.Warning => WarningColor,
        StatusButtonState.Play => PlayColor,
        _ => StopColor
    };

    protected override void OnClick(EventArgs e)
    {
        base.OnClick(e);
        Clicked?.Invoke(this, EventArgs.Empty);
    }

    private static Color WithAlpha(Color color, int alpha) =>
        Color.FromArgb(alpha, color.R, color.G, color.B);

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;

        // Фон как у родителя, чтобы свечение ложилось на цвет карточки.
        Color background = Parent?.BackColor ?? Color.FromArgb(29, 33, 41);
        using (var bgBrush = new SolidBrush(background))
            g.FillRectangle(bgBrush, ClientRectangle);

        Color c = CurrentColor;
        int inset = 5;
        var ringRect = new Rectangle(inset, inset, Width - inset * 2, Height - inset * 2);

        // Мягкое свечение: радиальный градиент от цвета к прозрачности.
        using (var glowPath = new GraphicsPath())
        {
            glowPath.AddEllipse(0, 0, Width, Height);
            using var glow = new PathGradientBrush(glowPath)
            {
                CenterColor = WithAlpha(c, _hover ? 96 : 56),
                SurroundColors = new[] { WithAlpha(c, 0) }
            };
            g.FillPath(glow, glowPath);
        }

        // Кольцо.
        using (var ringPen = new Pen(c, 2.4f))
            g.DrawEllipse(ringPen, ringRect);

        DrawGlyph(g, c);
    }

    private void DrawGlyph(Graphics g, Color color)
    {
        int cx = Width / 2;
        int cy = Height / 2;

        switch (_state)
        {
            case StatusButtonState.Warning:
            {
                // Восклицательный знак.
                using var pen = new Pen(color, 3f) { StartCap = LineCap.Round, EndCap = LineCap.Round };
                g.DrawLine(pen, cx, cy - 9, cx, cy + 2);
                using var dotBrush = new SolidBrush(color);
                g.FillEllipse(dotBrush, cx - 2, cy + 6, 4, 4);
                break;
            }

            case StatusButtonState.Play:
            {
                // Треугольник «пуск», как в медиаплеерах.
                using var brush = new SolidBrush(color);
                var triangle = new[]
                {
                    new Point(cx - 5, cy - 8),
                    new Point(cx - 5, cy + 8),
                    new Point(cx + 9, cy)
                };
                g.FillPolygon(brush, triangle);
                break;
            }

            default:
            {
                // Квадрат «стоп» со скруглёнными углами.
                using var brush = new SolidBrush(color);
                using var path = new GraphicsPath();
                var rect = new Rectangle(cx - 7, cy - 7, 14, 14);
                path.AddArc(rect.X, rect.Y, 5, 5, 180, 90);
                path.AddArc(rect.Right - 5, rect.Y, 5, 5, 270, 90);
                path.AddArc(rect.Right - 5, rect.Bottom - 5, 5, 5, 0, 90);
                path.AddArc(rect.X, rect.Bottom - 5, 5, 5, 90, 90);
                path.CloseFigure();
                g.FillPath(brush, path);
                break;
            }
        }
    }
}