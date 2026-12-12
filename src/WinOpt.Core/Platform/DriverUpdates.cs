namespace WinOpt.Core.Platform;

public record DriverOffer(string Id, int Revision, string Title, bool Interactive, bool Accepted)
{
    public bool Eligible => Accepted && !Interactive;
    public override string ToString() => Title;
}

public static class DriverUpdates
{
    private static dynamic Create(string name) =>
        Activator.CreateInstance(Type.GetTypeFromProgID("Microsoft.Update." + name, true)!)!;

    private static IEnumerable<(DriverOffer Offer, object Update)> Query(object session, bool online)
    {
        dynamic searcher = ((dynamic)session).CreateUpdateSearcher();
        searcher.Online = online;
        dynamic result = searcher.Search("IsInstalled=0 and IsHidden=0 and Type='Driver'");
        if ((int)result.ResultCode != 2) throw new InvalidOperationException("Windows Update tüm sonuçları döndürmedi.");
        for (int i = 0; i < result.Updates.Count; i++)
        {
            dynamic item = result.Updates[i];
            if ((int)item.Type != 2) continue;
            yield return (new DriverOffer((string)item.Identity.UpdateID, (int)item.Identity.RevisionNumber,
                (string)item.Title, (bool)item.InstallationBehavior.CanRequestUserInput, (bool)item.EulaAccepted), (object)item);
        }
    }

    public static DriverOffer[] Scan(bool online = true) =>
        Query((object)Create("Session"), online).Select(x => x.Offer).ToArray();

    internal static object Match(DriverOffer selected, IEnumerable<(DriverOffer Offer, object Update)> refreshed)
    {
        if (!selected.Eligible) throw new InvalidOperationException("Lisans veya etkileşim için Windows Update ekranını kullanın.");
        return refreshed.SingleOrDefault(x => x.Offer == selected).Update ??
            throw new InvalidOperationException("Teklif değişti. Sürücüleri yeniden tarayın.");
    }

    public static bool Install(DriverOffer selected)
    {
        dynamic session = Create("Session");
        dynamic update = Match(selected, Query((object)session, true));
        dynamic items = Create("UpdateColl");
        items.Add(update);
        dynamic installer = session.CreateUpdateInstaller();
        installer.Updates = items;
        if (installer.IsBusy || installer.RebootRequiredBeforeInstallation)
            throw new InvalidOperationException("Windows Update meşgul veya önceden yeniden başlatma gerekiyor.");
        if (!update.IsDownloaded)
        {
            dynamic downloader = session.CreateUpdateDownloader();
            downloader.Updates = items;
            dynamic download = downloader.Download();
            Check((int)download.GetUpdateResult(0).ResultCode, (int)download.GetUpdateResult(0).HResult);
        }
        dynamic result = installer.Install();
        dynamic detail = result.GetUpdateResult(0);
        Check((int)detail.ResultCode, (int)detail.HResult);
        return (bool)result.RebootRequired;
    }

    internal static void Check(int code, int hr)
    {
        if (code != 2 || hr < 0) throw new InvalidOperationException($"Windows Update işlemi doğrulanamadı (sonuç {code}, 0x{hr:X8}).");
    }
}
