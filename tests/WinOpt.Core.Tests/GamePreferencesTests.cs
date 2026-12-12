using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public sealed class GamePreferencesTests : IDisposable
{
    private readonly DirectoryInfo _folder = Directory.CreateTempSubdirectory("WinOptGameTests-");
    private string FileName => Path.Combine(_folder.FullName, "profiles.json");
    private GamePreferenceStore Store => new(FileName);
    public void Dispose() => _folder.Delete(true);

    private string Example(string folder)
    {
        var dir = _folder.CreateSubdirectory(folder);
        var path = Path.Combine(dir.FullName, "game.exe");
        File.WriteAllBytes(path, []);
        return path;
    }

    [Fact]
    public void SavesManualGamesByFullPathAndUpdatesRatherThanDuplicating()
    {
        var first = Example("A");
        var second = Example("B");
        Assert.Empty(Store.Load());
        Store.Save(first, "Örnek", GamePreferences.Profiles[0]);
        Store.Save(second, "Other", GamePreferences.Profiles[0]);
        Store.Save(Path.Combine(_folder.FullName, "A", ".", "GAME.EXE"), "  İzmir  ", GamePreferences.Profiles[1]);
        var loaded = Store.Load();
        Assert.Equal(2, loaded.Length);
        Assert.Same(GamePreferences.Profiles[1], loaded.Single(g => g.Title == "İzmir").Profile);
        Assert.Same(GamePreferences.Profiles[0], loaded.Single(g => g.Executable == second).Profile);
        Assert.DoesNotContain("gaming.mode.on", File.ReadAllText(FileName));
        File.Delete(first);
        Store.Remove(first);
        Assert.Equal(second, Assert.Single(Store.Load()).Executable);
        Assert.True(File.Exists(second));
    }

    [Fact]
    public void RejectsNonGamingProfilesAndMissingTargets()
    {
        var path = Example("A");
        Assert.Throws<InvalidDataException>(() => Store.Save(path, "A", OptimizationProfiles.All[0]));
        Assert.Throws<InvalidDataException>(() => Store.Save(path, " ", GamePreferences.Profiles[0]));
        Assert.Throws<FileNotFoundException>(() => Store.Save(path + ".exe", "A", GamePreferences.Profiles[0]));
        Assert.False(File.Exists(FileName));
    }

    [Theory]
    [InlineData("game.exe")]
    [InlineData(@"C:\Games\game.txt")]
    [InlineData(@"\\server\Games\game.exe")]
    [InlineData(@"C:\Games\game.exe:other.exe")]
    public void RejectsInvalidExecutable(string path) =>
        Assert.Throws<InvalidDataException>(() => GamePreferences.ValidateExecutable(path));

    [Theory]
    [InlineData("{")]
    [InlineData("[null]")]
    [InlineData("""[{"Executable":"C:\\game.exe","Title":"Test","Profile":"custom"}]""")]
    public void NeverOverwritesUnreadablePreferences(string content)
    {
        File.WriteAllText(FileName, content);
        var path = Example("Game");
        Assert.Throws<InvalidDataException>(() => Store.Save(path, "Test", GamePreferences.Profiles[0]));
        Assert.Equal(content, File.ReadAllText(FileName));
    }
}
