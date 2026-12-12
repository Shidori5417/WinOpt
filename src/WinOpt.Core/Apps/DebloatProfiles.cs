namespace WinOpt.Core.Apps;

public sealed record DebloatProfile(string Id, string Title, string Description, params string[] Names)
{
    public static IReadOnlyList<DebloatProfile> All { get; } =
    [
        new("light", "Haber ve öneriler", "Haberler, hava durumu, ipuçları ve geri bildirim araçları.",
            "Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.Getstarted", "Microsoft.WindowsFeedbackHub"),
        new("gaming", "Oyuncu", "Xbox ve Game Bar korunur. Haber, öneri ve telefon bağlantısı uygulamaları seçilir.",
            "Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.Getstarted", "Microsoft.YourPhone",
            "Microsoft.MicrosoftSolitaireCollection", "Microsoft.Copilot"),
        new("office", "Ofis", "Oyun uygulamaları seçilir. Xbox kitaplığı ve Game Bar kaydı etkilenebilir.",
            "Microsoft.GamingApp", "Microsoft.XboxGamingOverlay", "Microsoft.XboxApp", "Microsoft.MicrosoftSolitaireCollection"),
        new("media", "Alternatif medya oynatıcı", "Windows oynatıcılarını seçer. Satın alınmış içeriklere erişimi kontrol edin.",
            "Microsoft.ZuneMusic", "Microsoft.ZuneVideo"),
        new("legacy", "Eski 3B araçları", "3B görüntüleme ve karma gerçeklik araçlarını seçer. Yeniden kurulum sınırlı olabilir.",
            "Microsoft.MixedReality.Portal", "Microsoft.Microsoft3DViewer", "Microsoft.3DBuilder")
    ];

    public DebloatItem[] Select(IEnumerable<DebloatItem> items) =>
        items.Where(i => i.CanRemove && Names.Contains(i.App.Name, StringComparer.OrdinalIgnoreCase)).ToArray();
}
