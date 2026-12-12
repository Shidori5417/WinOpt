using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class SharedQueryTests
{
    [Fact]
    public async Task SharesQueriesAndInvalidates()
    {
        int reads = 0;
        var cache = new SharedQuery<int>(() => Interlocked.Increment(ref reads), TimeSpan.FromMinutes(1));
        var a = cache.Get();
        Assert.Same(a, cache.Get());
        Assert.Equal(1, await a);
        Assert.Equal(2, await cache.Get(true));
        cache.Clear();
        Assert.Equal(3, await cache.Get());
    }
}
