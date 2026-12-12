using System.Diagnostics;
using WinOpt.Core.Engine;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Platform;

public static class GameSession
{
    public const string Prefix = "OyunOturumu";
    public static Process? Find(string path)
    {
        Process? match = null;
        foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(path)))
        {
            try
            {
                if (match == null && p.Id != Environment.ProcessId &&
                    string.Equals(p.MainModule?.FileName, path, StringComparison.OrdinalIgnoreCase)) match = p;
            }
            catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception or NotSupportedException) { }
            finally { if (!ReferenceEquals(p, match)) p.Dispose(); }
        }
        return match;
    }

    public static async Task<string> Run(TweakEngine engine, TweakDef[] choices, Func<Task> wait, Action<string> report)
    {
        var clock = Stopwatch.StartNew();
        var applied = engine.Apply(choices, new() { Label = Prefix, CreateRestorePoint = false });
        var restored = true;
        try
        {
            if (applied.HasFailures || applied.Items.Any(i => i.Outcome == ApplyOutcome.NotApplicable))
                throw new InvalidOperationException("Profil eksiksiz uygulanamadı.");
            report("Profil etkin. Oyun kapanınca veya izleme durdurulunca geri alınacak.");
            await wait();
        }
        finally
        {
            if (applied.JournalPath != null)
                restored = !engine.Revert(applied.JournalPath).HasFailures;
        }
        return $"Oturum {clock.Elapsed:hh\\:mm\\:ss} • {applied.Items.Count(x => x.Outcome == ApplyOutcome.Applied)} değişiklik. " +
            (restored ? "Önceki durum korundu." : "Bazı ayarlar değişti. Geri Al kayıtlarını inceleyin.");
    }
}
