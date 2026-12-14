using System.Net;
using System.Net.Sockets;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Handlers;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Engine;

/// <summary>
/// Tweak motoru: Audit (gercek durumu oku) -> Apply (onceki durumu journal'a yaz, uygula, dogrula) -> Revert (journal'dan geri al).
/// </summary>
public sealed class TweakEngine
{
    private readonly HandlerRegistry _handlers;
    private readonly SystemContext _ctx;
    private readonly JournalStore _journals;

    /// <summary>Testler icin: yan etkili sistem islemleri (geri yukleme noktasi, kabuk yenileme, kart yeniden baslatma) kapatilabilir.</summary>
    public bool SideEffects { get; set; } = true;

    public TweakEngine(HandlerRegistry handlers, SystemContext ctx, JournalStore journals)
    {
        _handlers = handlers;
        _ctx = ctx;
        _journals = journals;
    }

    public SystemContext Context => _ctx;
    public JournalStore Journals => _journals;

    // ------------------------------------------------------------------ Audit
    public List<TweakStatus> Audit(IEnumerable<TweakDef> tweaks) => tweaks.Select(AuditOne).ToList();

    public TweakStatus AuditOne(TweakDef tweak)
    {
        if (tweak.MinBuild is int mb && _ctx.Build < mb)
            return new TweakStatus { Tweak = tweak, State = TweakState.NotApplicable, Reason = $"Windows build {mb}+ gerekli" };
        foreach (var c in tweak.Conditions ?? new())
            if (!_ctx.CheckCondition(c))
                return new TweakStatus { Tweak = tweak, State = TweakState.NotApplicable,
                    Reason = c == "hasBattery" ? "Pil algılanmadı" : $"Koşul sağlanmıyor: {c}" };

        var actions = new List<ActionStatus>();
        try
        {
            for (var i = 0; i < tweak.Actions.Count; i++)
            {
                var h = _handlers.Get(J.Req(tweak.Actions[i], "type"));
                foreach (var inst in h.Expand(tweak, i, tweak.Actions[i], _ctx))
                {
                    try { actions.Add(new ActionStatus { Instance = inst, Result = h.Detect(inst, _ctx) }); }
                    catch (Exception ex) { actions.Add(new ActionStatus { Instance = inst, Error = ex.Message }); }
                }
            }
        }
        catch (Exception ex)
        {
            return new TweakStatus { Tweak = tweak, State = TweakState.Error, Actions = actions, Reason = ex.Message };
        }

        var state = Aggregate(actions);
        return new TweakStatus { Tweak = tweak, State = state, Actions = actions,
            Reason = state == TweakState.NotApplicable ? actions.FirstOrDefault()?.Result?.Note ?? "Bu sistemde uygulanacak hedef yok" : null };
    }

    private static TweakState Aggregate(List<ActionStatus> actions)
    {
        if (actions.Any(a => a.Error is not null)) return TweakState.Error;
        var relevant = actions.Where(a => a.Result!.State != DetectState.NotApplicable).ToList();
        if (relevant.Count == 0) return TweakState.NotApplicable;
        var applied = relevant.Count(a => a.Result!.State == DetectState.Applied);
        return applied == relevant.Count ? TweakState.Applied : applied == 0 ? TweakState.NotApplied : TweakState.Partial;
    }

    // ------------------------------------------------------------------ Apply
    public ApplyResult Apply(IEnumerable<TweakDef> tweaks, ApplyOptions options)
    {
        var result = new ApplyResult();
        var selected = tweaks.ToList();
        var types = selected.SelectMany(t => t.Actions).Select(a => J.Str(a, "type")).ToHashSet();
        if (types.Contains("powerPlan") && types.Contains("powerSetting"))
            throw new ArgumentException("Önce güç planını uygulayın. Ardından etkin planın ayarlarını ayrı seçin.");
        if (selected.Where(t => t.ExclusiveGroup != null).GroupBy(t => t.ExclusiveGroup).Any(g => g.Count() > 1))
            throw new ArgumentException("Aynı gruptan yalnızca bir seçenek uygulanabilir.");
        var statuses = Audit(selected);
        var schemes = statuses.SelectMany(s => s.Actions)
            .Where(a => a.Instance.Type == "powerSetting")
            .Select(a => J.Str(a.Result?.Before, "scheme"))
            .OfType<string>().Select(Guid.Parse).Distinct().ToList();
        if (schemes.Count > 1 || (schemes.Count == 1 && options.ExpectedPowerScheme is Guid expected && schemes[0] != expected))
            throw new InvalidOperationException("Etkin güç planı değişti. Yeniden denetleyin.");
        if (schemes.Count == 1) result.PowerScheme = schemes[0];
        var todo = statuses.Where(s => s.State is TweakState.NotApplied or TweakState.Partial).ToList();

        foreach (var s in statuses.Where(s => s.State is TweakState.Applied))
            result.Items.Add(new ApplyItemResult(s.Tweak.Id, s.Tweak.Title, ApplyOutcome.AlreadyApplied));
        foreach (var s in statuses.Where(s => s.State is TweakState.NotApplicable))
            result.Items.Add(new ApplyItemResult(s.Tweak.Id, s.Tweak.Title, ApplyOutcome.NotApplicable, s.Reason));
        foreach (var s in statuses.Where(s => s.State is TweakState.Error))
            result.Items.Add(new ApplyItemResult(s.Tweak.Id, s.Tweak.Title, ApplyOutcome.Failed,
                s.Reason ?? string.Join("; ", s.Actions.Where(a => a.Error is not null).Select(a => $"{a.Instance.Label}: {a.Error}"))));

        if (options.DryRun)
        {
            foreach (var s in todo)
                foreach (var a in s.Actions.Where(a => a.Result?.State == DetectState.NotApplied))
                    result.Items.Add(new ApplyItemResult(s.Tweak.Id, a.Instance.Label, ApplyOutcome.Planned, $"şimdi: {a.Result!.Current}"));
            return result;
        }
        if (todo.Count == 0) return result;

        if (options.CreateRestorePoint && SideEffects)
        {
            var (ok, msg) = RestorePoint.Create($"WinOpt - {options.Label}");
            options.Log?.Invoke(msg);
            result.Notes.Add(msg);
        }

        var path = _journals.NewPath(options.Label);
        var journal = new JournalFile { Label = options.Label, WindowsBuild = _ctx.BuildString };
        result.JournalPath = path;

        foreach (var s in todo)
        {
            foreach (var a in s.Actions.Where(a => a.Result?.State == DetectState.NotApplied))
            {
                var h = _handlers.Get(a.Instance.Type);
                var entry = new JournalEntry
                {
                    TweakId = s.Tweak.Id, Key = a.Instance.Key, Label = a.Instance.Label, Refresh = s.Tweak.Refresh,
                    Action = (JsonObject)a.Instance.Action.DeepClone(), Before = a.Result!.Before?.DeepClone()
                };
                journal.Entries.Add(entry);
                _journals.Save(path, journal);
                try
                {
                    h.Apply(a.Instance, _ctx);
                    var after = h.Detect(a.Instance, _ctx);
                    var verified = entry.Verified = after.State == DetectState.Applied;
                    result.RefreshKinds.Add(s.Tweak.Refresh);
                    result.Items.Add(new ApplyItemResult(s.Tweak.Id, a.Instance.Label,
                        verified ? ApplyOutcome.Applied : ApplyOutcome.Unverified, $"şimdi: {after.Current}"));
                }
                catch (Exception ex)
                {
                    result.Items.Add(new ApplyItemResult(s.Tweak.Id, a.Instance.Label, ApplyOutcome.Failed, ex.Message));
                }
                _journals.Save(path, journal);
                options.Log?.Invoke($"{s.Tweak.Id}: {a.Instance.Label}");
            }
        }

        if (journal.Entries.Count == 0)
        {
            File.Delete(path);
            result.JournalPath = null;
        }
        FinishSideEffects(result.RefreshKinds, options.RestartExplorer, result.Notes);
        return result;
    }

    // ------------------------------------------------------------------ Revert
    public RevertResult Revert(string journalPath, bool restartExplorer = false)
    {
        var journal = _journals.Load(journalPath);
        var result = new RevertResult { JournalPath = journalPath };

        for (int index = journal.Entries.Count - 1; index >= 0; index--)
        {
            var e = journal.Entries[index];
            try
            {
                var type = J.Req(e.Action, "type");
                if (e.Before is not JsonObject { Count: > 0 })
                    throw new InvalidDataException("Önceki durum eksik. Değer korunuyor.");
                if (type is "registry" or "gpuPreference" &&
                    (e.Before["exists"] is not JsonValue flag || !flag.TryGetValue<bool>(out var exists) ||
                     exists && (e.Before["kind"] == null || e.Before["value"] == null)))
                    throw new InvalidDataException("Önceki kayıt defteri değeri eksik. Değer korunuyor.");
                if (type == "dnsServers" &&
                    (!ValidDnsSnapshot(e.Before["staticV4"], AddressFamily.InterNetwork) ||
                     !ValidDnsSnapshot(e.Before["staticV6"], AddressFamily.InterNetworkV6)))
                    throw new InvalidDataException("Önceki DNS ayarları eksik veya geçersiz. Mevcut ayarlar korundu.");
                var handler = _handlers.Get(type);
                var instance = new ActionInstance
                {
                    Action = (JsonObject)e.Action.DeepClone(), Key = e.Key, Label = e.Label, ActionIndex = 0, Type = type, TweakId = e.TweakId
                };
                var current = handler.Detect(instance, _ctx);
                if (!IsRestored(type, current, e.Before))
                {
                    if (!CanRevertFrom(e, current.State))
                        throw new InvalidOperationException("Değer değişti veya okunamıyor. Üzerine yazılmadı.");
                    if (type == "dnsServers" && J.List(e.Action, "ipv6").Count == 0 &&
                        !SameServers(current.Before, e.Before, "staticV6"))
                        throw new InvalidOperationException("IPv6 DNS ayarı sonradan değişti. Üzerine yazılmadı.");
                    handler.Revert(e.Action, e.Before, _ctx);
                    result.RefreshKinds.Add(e.Refresh);
                    if (!IsRestored(type, handler.Detect(instance, _ctx), e.Before))
                        throw new InvalidOperationException("Geri alma doğrulanamadı. Kayıt yeniden denenebilir.");
                }
                journal.Entries.RemoveAt(index);
                journal.RevertedEntries.Add(e);
                _journals.Save(journalPath, journal);
                result.Items.Add(new RevertItemResult(e.TweakId, e.Label, true));
            }
            catch (Exception ex)
            {
                result.Items.Add(new RevertItemResult(e.TweakId, e.Label, false, ex.Message));
            }
        }

        var notes = new List<string>();
        FinishSideEffects(result.RefreshKinds, restartExplorer, notes);
        if (!result.HasFailures) _journals.MarkReverted(journalPath);
        return result;
    }

    /// <summary>
    /// Geri alma yalnizca hedef durum hala "Uygulandi" ise guvenlidir: aksi halde kullanici degeri sonradan degistirmis olabilir.
    /// Tek istisna: Apply sirasinda yarida kalan veya dogrulanamayan kayit (Verified=false). Cok adimli eylemlerde
    /// (ornek: DNS IPv4 yazildi, IPv6 yazilamadi) sistem kismen degismistir, Detect ise "NotApplied" dondurur;
    /// bu kaydin onceki durumu zaten motorun kendi yazdigi anlik goruntudur, bu yuzden geri yuklenebilir.
    /// Okunamayan durum (NotApplicable) hicbir zaman ustune yazilmaz.
    /// </summary>
    internal static bool CanRevertFrom(JournalEntry entry, DetectState current) =>
        current == DetectState.Applied || (!entry.Verified && current == DetectState.NotApplied);

    private static bool IsRestored(string type, DetectResult current, JsonNode before)
    {
        if (current.State == DetectState.NotApplicable || current.Before == null) return false;
        // Other values can legitimately keep the parent registry key alive.
        if (type is "registry" or "gpuPreference" &&
            !J.Bool(before, "exists", true) && !J.Bool(current.Before, "exists", true)) return true;
        // Running state may change independently of a service's startup mode.
        if (type == "service" && J.Str(before, "startup") is string startup)
            return startup == J.Str(current.Before, "startup");
        if (type == "dnsServers")
            return SameServers(current.Before, before, "staticV4") && SameServers(current.Before, before, "staticV6");
        return JsonNode.DeepEquals(current.Before, before);
    }

    private static bool ValidDnsSnapshot(JsonNode? node, AddressFamily family)
    {
        if (node is not JsonValue value || !value.TryGetValue<string>(out var raw)) return false;
        // Only an explicitly empty list represents DHCP. Validate both families before netsh writes either.
        if (raw.Length == 0) return true;
        var servers = DnsServersHandler.Split(raw);
        return servers.Count > 0 && servers.All(s => IPAddress.TryParse(s, out var ip) && ip.AddressFamily == family);
    }

    private static bool SameServers(JsonNode? current, JsonNode before, string family) =>
        J.Str(current, family) is string actual && J.Str(before, family) is string expected &&
        DnsServersHandler.Split(actual).SequenceEqual(DnsServersHandler.Split(expected), StringComparer.OrdinalIgnoreCase);

    // ------------------------------------------------------------------ yan etkiler
    private void FinishSideEffects(HashSet<string> kinds, bool restartExplorer, List<string> notes)
    {
        if (!SideEffects) { _ctx.AdaptersToRestart.Clear(); return; }

        foreach (var guid in _ctx.AdaptersToRestart)
        {
            try { AdapterControl.Restart(guid); notes.Add($"Ağ kartı yeniden başlatıldı: {guid}"); }
            catch (Exception ex) { notes.Add($"Ağ kartı yeniden başlatılamadı ({guid}): {ex.Message} - bilgisayarı yeniden başlatın."); }
        }
        _ctx.AdaptersToRestart.Clear();

        if (kinds.Overlaps(new[] { "broadcast", "explorer", "signout", "mouse" })) ShellRefresh.Broadcast();
        if (kinds.Contains("mouse")) ShellRefresh.ApplyMouseFromRegistry();
        if (kinds.Contains("explorer"))
        {
            if (restartExplorer) { ShellRefresh.RestartExplorer(); notes.Add("Explorer yeniden başlatıldı."); }
            else notes.Add("Görev çubuğu/Gezgin değişiklikleri için Explorer'ı yeniden başlatın (--restart-explorer) veya oturumu kapatıp açın.");
        }
        if (kinds.Contains("signout")) notes.Add("Bazı ayarlar oturumu kapatıp açınca tam etkinleşir.");
        if (kinds.Contains("reboot")) notes.Add("Bazı ayarlar yeniden başlatınca etkinleşir.");
    }
}
