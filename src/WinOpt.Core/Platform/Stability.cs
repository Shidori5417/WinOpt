namespace WinOpt.Core.Platform;

public static class Stability
{
    private const int CriticalWeight = 20;
    private const int ErrorWeight = 2;
    private const int AppWeight = 5;

    public static int? Score(HealthLog system, HealthLog apps, int days)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(days);
        if (system.Truncated || apps.Truncated || system.Error != null || apps.Error != null)
            return null;

        int critical = system.Events.Count(e => e.Critical);
        int errors = system.Events.Length - critical;
        long weighted = (long)critical * CriticalWeight + (long)errors * ErrorWeight + (long)apps.Events.Length * AppWeight;
        double daily = Math.Round((double)weighted / days, MidpointRounding.AwayFromZero);
        return (int)Math.Max(0, 100 - daily);
    }

    public static string Explain(HealthLog system, HealthLog apps, int days)
    {
        if (Score(system, apps, days) == null)
            return "Günlükler eksik okunduğu veya kayıt sınırı aşıldığı için kararlılık puanı hesaplanamadı.";

        return $"WinOpt tahmini • {days} günlük dönemde kritik sistem olayı {CriticalWeight}, diğer sistem hatası {ErrorWeight}, " +
               $"uygulama çökmesi veya donması {AppWeight} puan düşürür. Toplam kesinti gün sayısına bölünüp yuvarlanır " +
               "ve 100’den çıkarılır. En düşük puan 0’dır. Yalnızca kayıtlı olayları yansıtır.";
    }
}
