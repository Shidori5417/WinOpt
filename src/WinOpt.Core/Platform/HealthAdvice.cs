namespace WinOpt.Core.Platform;

public static class HealthAdvice
{
    public static string[] Suggest(HealthLog system, HealthLog apps)
    {
        var tips = new List<string>();
        static bool Is(HealthEvent e, string source, int id) =>
            e.Id == id && string.Equals(e.Source, source, StringComparison.OrdinalIgnoreCase);

        void Add(Func<HealthEvent, bool> matches, string text)
        {
            int count = system.Events.Count(matches);
            if (count > 0) tips.Add($"{count} kayıt • {text}");
        }

        Add(e => Is(e, "Ntfs", 55) || Is(e, "Microsoft-Windows-Ntfs", 55) || Is(e, "disk", 7),
            "Depolama hatası kaydedildi. Önce yedeklerinizi kontrol edin, ardından Ölçüm merkezi üzerinden disk sağlığını inceleyin.");
        Add(e => Is(e, "Microsoft-Windows-WHEA-Logger", 18),
            "Donanım hatası bildirildi. Olay Görüntüleyicisi’nde WHEA kaydının ayrıntılarını ve üreticinin tanılama araçlarını inceleyin.");
        Add(e => Is(e, "Microsoft-Windows-Kernel-Power", 41),
            "Beklenmeyen kapanma kaydı var. Önceki hataları ve varsa mavi ekran kodunu inceleyin. Bu kayıt tek başına nedeni göstermez.");
        Add(e => Is(e, "Service Control Manager", 7026),
            "Başlangıç sürücüsü yüklenemedi. Olaydaki sürücü adını Aygıt Yöneticisi ve Sürücüler ekranıyla karşılaştırın.");

        var repeated = apps.Events
            .Where(e => Is(e, "Application Error", 1000) || Is(e, "Application Hang", 1002))
            .Select(e => e.App)
            .Where(name => !string.IsNullOrWhiteSpace(name) && name != "Bilinmeyen uygulama")
            .GroupBy(name => name, StringComparer.OrdinalIgnoreCase)
            .Where(group => group.Count() >= 2)
            .OrderByDescending(group => group.Count())
            .ThenBy(group => group.Key, StringComparer.OrdinalIgnoreCase);
        foreach (var group in repeated.Take(5 - tips.Count))
            tips.Add($"{group.Key} • {group.Count()} çökme veya donma kaydı. Uygulama güncellemelerini kontrol edin ve hatanın hangi işlemde tekrarlandığını not edin.");
        return tips.ToArray();
    }
}
