using System.Diagnostics.Eventing.Reader;
using System.Security;

namespace WinOpt.Core.Platform;

public sealed record HealthEvent(DateTimeOffset Time, string Source, int Id, bool Critical, string? App);
public sealed record HealthLog(HealthEvent[] Events, bool Truncated, string? Error);

public static class HealthLogs
{
    public const int Limit = 1000;
    private const string Unknown = "Bilinmeyen uygulama";

    internal static string Query(bool application, int days)
    {
        if (days is < 1 or > 365) throw new ArgumentOutOfRangeException(nameof(days));
        var filter = application
            ? "((EventID=1000 and Provider[@Name='Application Error']) or (EventID=1002 and Provider[@Name='Application Hang']))"
            : "(Level=1 or Level=2)";
        return FormattableString.Invariant(
            $"*[System[TimeCreated[timediff(@SystemTime) >= 0 and timediff(@SystemTime) <= {days * 86400000L}] and {filter}]]");
    }

    internal static string ApplicationName(string? value)
    {
        if (string.IsNullOrWhiteSpace(value) || value.Any(char.IsControl)) return Unknown;
        var name = Path.GetFileName(value.Trim());
        if (name.Length is <= 4 or > 255 || !name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)
            || name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0
            || name.Any(c => char.GetUnicodeCategory(c) == System.Globalization.UnicodeCategory.Format))
            return Unknown;
        return name;
    }

    public static HealthLog Read(bool application, int days, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        var channel = application ? "Application" : "System";
        var query = new EventLogQuery(channel, PathType.LogName, Query(application, days)) { ReverseDirection = true };
        var events = new List<HealthEvent>();
        try
        {
            using var reader = new EventLogReader(query);
            using var cancellation = token.Register(() =>
            {
                try { reader.CancelReading(); }
                catch (EventLogException) { } // A read may already have finished.
            });
            while (true)
            {
                token.ThrowIfCancellationRequested();
                using var entry = reader.ReadEvent();
                token.ThrowIfCancellationRequested();
                if (entry == null) return new(events.ToArray(), false, null);
                if (events.Count == Limit) return new(events.ToArray(), true, null);
                if (entry.TimeCreated is not DateTime time)
                    return new(events.ToArray(), false, "Bazı kayıtlarda olay zamanı okunamadı.");
                // Only the first insertion string identifies the app in these two providers.
                var app = application ? ApplicationName(entry.Properties.FirstOrDefault()?.Value as string) : null;
                events.Add(new(new DateTimeOffset(time), entry.ProviderName ?? "Bilinmeyen kaynak",
                    entry.Id, entry.Level == 1, app));
            }
        }
        catch (Exception ex) when (ex is EventLogException or UnauthorizedAccessException or SecurityException or IOException)
        {
            token.ThrowIfCancellationRequested();
            return new(events.ToArray(), false, ex is UnauthorizedAccessException or SecurityException
                ? "Olay günlüğüne erişim izni yok." : "Olay günlüğü tam olarak okunamadı. Yeniden deneyin.");
        }
    }
}
