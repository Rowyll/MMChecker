namespace MMChecker;

/// <summary>
/// Достаёт дескриптор иконки приложения (HICON) из встроенного app.ico —
/// без System.Drawing: парсим заголовок ICO, выбираем подходящий размер
/// и создаём HICON через CreateIconFromResourceEx.
/// </summary>
public static class TrayIconFactory
{
    private const int IdiApplication = 32512;

    public static IntPtr CreateIconHandle()
    {
        try
        {
            using var stream = typeof(TrayIconFactory).Assembly.GetManifestResourceStream("MMChecker.app.ico");
            if (stream != null)
            {
                var bytes = new byte[stream.Length];
                int read = 0;
                while (read < bytes.Length)
                {
                    int n = stream.Read(bytes, read, bytes.Length - read);
                    if (n <= 0) break;
                    read += n;
                }

                IntPtr hIcon = IconFromIcoBytes(bytes);
                if (hIcon != IntPtr.Zero) return hIcon;
            }
        }
        catch
        {
            // При любой проблеме — стандартная иконка приложения Windows.
        }

        return NativeMethods.LoadIconW(IntPtr.Zero, new IntPtr(IdiApplication), 0);
    }

    /// <summary>
    /// Разбирает ICO-контейнер (ICONDIR + записи по 16 байт) и создаёт HICON
    /// из выбранного изображения. Для трея preferring 32 px, иначе — минимальный ≥16 px.
    /// </summary>
    private static IntPtr IconFromIcoBytes(byte[] b)
    {
        if (b.Length < 6) return IntPtr.Zero;

        int count = b[4] | (b[5] << 8);
        if (count <= 0) return IntPtr.Zero;

        int bestIndex = -1;
        int bestWidth = int.MaxValue;

        for (int i = 0; i < count; i++)
        {
            int off = 6 + i * 16;
            if (off + 16 > b.Length) break;

            int width = b[off] == 0 ? 256 : b[off];
            if (width >= 16 && width < bestWidth)
            {
                bestWidth = width;
                bestIndex = i;
            }
            if (width == 32) break; // идеальный размер для трея — берём сразу
        }

        if (bestIndex < 0) return IntPtr.Zero;

        int entry = 6 + bestIndex * 16;
        int size = BitConverter.ToInt32(b, entry + 8);
        int offset = BitConverter.ToInt32(b, entry + 12);
        if (size <= 0 || offset < 0 || offset + size > b.Length) return IntPtr.Zero;

        // Срез изображения записи — это BITMAPINFOHEADER + маски, формат icon resource.
        var slice = new byte[size];
        Array.Copy(b, offset, slice, 0, size);

        int height = b[entry + 1] == 0 ? 256 : b[entry + 1];
        return NativeMethods.CreateIconFromResourceEx(slice, (uint)size, true, 0x00030000, bestWidth, height, 0);
    }
}