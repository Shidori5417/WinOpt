using WinOpt.Core.Handlers;

namespace WinOpt.Core.Engine;

public sealed class HandlerRegistry
{
    private readonly Dictionary<string, IActionHandler> _handlers = new(StringComparer.Ordinal);

    public HandlerRegistry Register(IActionHandler handler)
    {
        _handlers[handler.Type] = handler;
        return this;
    }

    public IActionHandler? Find(string? type) => type is not null && _handlers.TryGetValue(type, out var h) ? h : null;

    public IActionHandler Get(string type) => Find(type) ?? throw new InvalidOperationException($"Bilinmeyen eylem turu: {type}");

    public IEnumerable<string> Types => _handlers.Keys;

    public static HandlerRegistry CreateDefault() => new HandlerRegistry()
        .Register(new RegistryHandler())
        .Register(new GpuPreferenceHandler())
        .Register(new ScheduledTaskHandler())
        .Register(new ServiceHandler())
        .Register(new StartupEntryHandler(new StartupManager()))
        .Register(new PowerPlanHandler())
        .Register(new PowerSettingHandler())
        .Register(new NetAdapterPropertyHandler())
        .Register(new DnsServersHandler())
        .Register(new DohServerHandler())
        .Register(new TcpGlobalHandler());
}
