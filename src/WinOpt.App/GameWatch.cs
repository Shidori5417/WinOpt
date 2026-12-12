using WinOpt.Core.Platform;
using WinOpt.Core.Engine;

namespace WinOpt.App;

internal static class GameWatch
{
    private static CancellationTokenSource? _source;
    public static bool Active => _source != null;
    public static string Status { get; private set; } = "İzleme kapalı.";
    public static event Action? Changed;
    public static void Stop() => _source?.Cancel();

    private static void Show(string message)
    {
        Status = message;
        Changed?.Invoke();
    }

    public static async Task ConfirmAndWatch(string path, OptimizationProfile profile)
    {
        if (Active) throw new InvalidOperationException("Önce etkin oyun izlemesini durdurun.");
        if (!GamePreferences.Profiles.Contains(profile)) throw new InvalidDataException("Geçersiz oyun profili.");
        path = GamePreferences.ValidateExecutable(path);
        var choices = OptimizationProfiles.Resolve(Services.Tweaks.AllTweaks, profile.Ids);
        if (!await App.Window!.ConfirmAsync(profile.Title,
            path + "\nOyunu kendiniz açın. İlk eşleşen işlem için bu ayarlar geçici olarak uygulanır. " +
            "Oyun kapanınca veya izleme durdurulunca WinOpt değişiklikleri geri almayı dener.",
            choices.Select(t => $"{t.Title} {t.Breaks}".TrimEnd()), "İzlemeyi başlat")) return;
        await Watch(path, profile);
    }

    public static async Task Watch(string path, OptimizationProfile profile)
    {
        if (Active) return;
        using var source = new CancellationTokenSource();
        _source = source;
        var token = source.Token;
        try
        {
            var choices = OptimizationProfiles.Resolve(Services.Tweaks.AllTweaks, profile.Ids);
            Show($"{Path.GetFileName(path)} bekleniyor • {profile.Title}");
            while (true)
            {
                token.ThrowIfCancellationRequested();
                using var game = await Task.Run(() => GameSession.Find(path), token);
                if (game == null) { await Task.Delay(2000, token); continue; }
                await Services.Busy.WaitAsync(token);
                try
                {
                    token.ThrowIfCancellationRequested();
                    if (game.HasExited) continue;
                    var progress = new Progress<string>(Show);
                    var summary = await Task.Run(() => GameSession.Run(Services.Engine, choices, async () =>
                    {
                        try { await game.WaitForExitAsync(token); }
                        catch (OperationCanceledException) when (token.IsCancellationRequested) { }
                    }, ((IProgress<string>)progress).Report));
                    Show($"{Path.GetFileName(path)} • {profile.Title}\n{summary}");
                    return;
                }
                finally { Services.Busy.Release(); }
            }
        }
        catch (OperationCanceledException) { Show("İzleme durduruldu."); }
        catch (Exception ex) { Show(ex.Message + " Geri Al kayıtlarını kontrol edin."); }
        finally { _source = null; Changed?.Invoke(); }
    }
}
