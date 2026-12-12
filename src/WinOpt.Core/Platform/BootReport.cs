using System.Xml.Linq;

namespace WinOpt.Core.Platform;

public static class BootReport
{
    public static string Parse(string xml)
    {
        var lines = new List<string>();
        foreach (var ev in XDocument.Parse(xml).Descendants().Where(x => x.Name.LocalName == "Event"))
        {
            var fields = ev.Descendants().Where(x => x.Name.LocalName == "Data").ToList();
            string? Get(string name) => fields.FirstOrDefault(x => (string?)x.Attribute("Name") == name)?.Value;
            var date = ev.Descendants().FirstOrDefault(x => x.Name.LocalName == "TimeCreated")?.Attribute("SystemTime")?.Value;
            var stamp = DateTimeOffset.TryParse(date, out var time) ? time.LocalDateTime.ToString("g") : "—";
            if (uint.TryParse(Get("BootTime"), out var boot))
                lines.Add($"{stamp}   •   {boot / 1000d:N1} sn   •   Ana aşama {Get("MainPathBootTime") ?? "—"} ms");
            else if (uint.TryParse(Get("DegradationTime"), out var delay))
                lines.Add($"{stamp}   •   {Get("Name") ?? "Bileşen"}   •   Ek süre {delay:N0} ms");
        }
        return lines.Count > 0 ? string.Join("\n", lines) : "Bu günlükte ölçüm bulunamadı.";
    }

    public static string Read(CancellationToken token)
    {
        var lines = new List<string>();
        foreach (var (title, query) in new[] { ("Son 10 açılış", "EventID=100"), ("Kaydedilen yavaşlamalar", "EventID=101 or EventID=103") })
        {
            token.ThrowIfCancellationRequested();
            lines.Add(title);
            try
            {
                lines.Add(Parse(ProcessRunner.Run("wevtutil.exe", "qe", "Microsoft-Windows-Diagnostics-Performance/Operational",
                    $"/q:*[System[({query})]]", "/c:10", "/rd:true", "/f:xml", "/e:Events")));
            }
            catch (Exception ex) { lines.Add("Günlük okunamadı. " + ex.Message); }
        }
        lines.Add("\nMicrosoft klasörü dışındaki açılış ve oturum açma görevleri");
        var count = lines.Count;
        try
        {
            dynamic service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service")!)!;
            service.Connect();
            void Scan(dynamic folder)
            {
                token.ThrowIfCancellationRequested();
                try
                {
                    foreach (dynamic task in folder.GetTasks(0))
                    {
                        foreach (dynamic trigger in task.Definition.Triggers)
                            if ((int)trigger.Type is 8 or 9)
                            {
                                lines.Add($"{task.Path}   •   {((bool)task.Enabled ? "Etkin" : "Devre dışı")}   •   {((int)trigger.Type == 8 ? "Açılış" : "Oturum")}");
                                break;
                            }
                    }
                    foreach (dynamic child in folder.GetFolders(0))
                        if (!string.Equals((string)child.Path, @"\Microsoft", StringComparison.OrdinalIgnoreCase)) Scan(child);
                }
                catch (Exception ex) when (ex is UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
                { lines.Add("Bazı görevler okunamadı."); }
            }
            Scan(service.GetFolder(@"\"));
            if (lines.Count == count) lines.Add("Eşleşen görünür görev yok.");
        }
        catch (Exception ex) when (ex is not OperationCanceledException) { lines.Add(ex.Message); }
        return string.Join("\n", lines);
    }
}
