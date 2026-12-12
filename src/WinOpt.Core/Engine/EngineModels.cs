using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Engine;

public enum DetectState { Applied, NotApplied, NotApplicable }

/// <summary>Bir eylemin gercek sistemdeki durumu. Before: geri alma icin saklanacak "onceki durum".</summary>
public sealed record DetectResult(DetectState State, string Current, JsonNode? Before, string? Note = null)
{
    public static DetectResult NotApplicable(string why) => new(DetectState.NotApplicable, why, null, why);
}

/// <summary>
/// Katalogdaki bir eylemin somut hali. "forEach" gibi coklayan eylemler (ornegin ag karti basina)
/// birden fazla ornege acilir. Action: yer tutuculari cozulmus, geri alma icin yeterli tam parametreler.
/// </summary>
public sealed class ActionInstance
{
    public required string TweakId { get; init; }
    public required int ActionIndex { get; init; }
    public required string Key { get; init; }
    public required string Type { get; init; }
    public required JsonObject Action { get; init; }
    public required string Label { get; init; }
    public bool RequiresAdmin { get; init; } = true;
}

public enum TweakState { Applied, NotApplied, Partial, NotApplicable, Error }

public sealed class ActionStatus
{
    public required ActionInstance Instance { get; init; }
    public DetectResult? Result { get; init; }
    public string? Error { get; init; }
}

public sealed class TweakStatus
{
    public required TweakDef Tweak { get; init; }
    public required TweakState State { get; init; }
    public List<ActionStatus> Actions { get; init; } = new();
    public string? Reason { get; init; }

    public bool RequiresAdmin => Actions.Any(a => a.Instance.RequiresAdmin);
}

public enum ApplyOutcome { Applied, AlreadyApplied, NotApplicable, Unverified, Failed, Planned }

public sealed record ApplyItemResult(string TweakId, string Label, ApplyOutcome Outcome, string? Message = null);

public sealed class ApplyResult
{
    public Guid? PowerScheme { get; set; }
    public string? JournalPath { get; set; }
    public List<ApplyItemResult> Items { get; } = new();
    public HashSet<string> RefreshKinds { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> Notes { get; } = new();
    public bool HasFailures => Items.Any(i => i.Outcome is ApplyOutcome.Failed or ApplyOutcome.Unverified);
}

public sealed record RevertItemResult(string TweakId, string Label, bool Success, string? Message = null);

public sealed class RevertResult
{
    public string JournalPath { get; set; } = "";
    public List<RevertItemResult> Items { get; } = new();
    public HashSet<string> RefreshKinds { get; } = new(StringComparer.OrdinalIgnoreCase);
    public bool HasFailures => Items.Any(i => !i.Success);
}

public sealed class ApplyOptions
{
    public Guid? ExpectedPowerScheme { get; set; }
    public bool CreateRestorePoint { get; set; } = true;
    public bool RestartExplorer { get; set; }
    public bool DryRun { get; set; }
    public string Label { get; set; } = "winopt";
    public Action<string>? Log { get; set; }
}
