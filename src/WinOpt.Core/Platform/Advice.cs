using WinOpt.Core.Engine;

namespace WinOpt.Core.Platform;

public record Advice(OptimizationProfile Profile, string Summary)
{
    public static Advice Evaluate(bool battery, double total, double used, double freePercent, string gpu, string purpose, string? pci = null)
    {
        var notes = new List<string> { $"RAM {used:N1} / {total:N1} GiB   •   Sistem diski %{freePercent:N0} boş", gpu };
        if (freePercent < 10) notes.Add("Boş alan düşük. Disk analizinden büyük klasörleri inceleyin.");
        if (total > 0 && used / total >= .85) notes.Add("Bellek kullanımı yüksek. Süreçleri yük altında tekrar ölçün.");
        if (gpu.Contains("Arc", StringComparison.OrdinalIgnoreCase)) notes.Add(pci ?? "Intel Arc için Resizable BAR durumunu Intel destek aracında doğrulayın.");
        var profile = purpose switch
        {
            "Oyun" => OptimizationProfiles.All[1],
            "Geliştirme" => OptimizationProfiles.All[6],
            "Gizlilik" => OptimizationProfiles.All[5],
            _ when total > 0 && (total <= 8 || used / total >= .85) => OptimizationProfiles.All[3],
            _ => OptimizationProfiles.Recommend(battery, total)
        };
        notes.Add($"Öneri • {profile.Title} — {profile.Description}");
        return new(profile, string.Join("\n", notes));
    }

    public static Advice Read(bool battery, string purpose)
    {
        var ram = PerformanceSample.Memory();
        var disk = new DriveInfo(Path.GetPathRoot(Environment.SystemDirectory)!);
        var gpu = string.Join(", ", Hardware.Read().Where(r => r.Category == "Ekran kartı").Select(r => $"{r.Model} • {r.Details}"));
        return Evaluate(battery, ram.Total, ram.Used, 100d * disk.AvailableFreeSpace / disk.TotalSize, gpu, purpose,
            gpu.Contains("Arc", StringComparison.OrdinalIgnoreCase) ? IntelPci.Read() : null);
    }
}
