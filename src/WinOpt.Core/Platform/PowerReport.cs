namespace WinOpt.Core.Platform;

public static class PowerReport
{
    public static string Read(CancellationToken token)
    {
        var lines = new List<string>();
        foreach (var (title, option) in new[] { ("Güç planları", "/list"), ("Desteklenen uyku durumları", "/a"),
            ("Son uyandırma", "/lastwake"), ("Uyandırma zamanlayıcıları", "/waketimers"), ("Uykuyu engelleyen istekler", "/requests") })
        {
            token.ThrowIfCancellationRequested();
            lines.Add(title);
            try { lines.Add(ProcessRunner.Run("powercfg.exe", option).Trim()); }
            catch (Exception ex) { lines.Add("Okunamadı. Yönetici izni gerekebilir. " + ex.Message); }
        }
        return string.Join("\n", lines);
    }
}
