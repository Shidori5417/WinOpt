using System.Text.Json;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class GameLibraryTests : IDisposable
{
    private readonly DirectoryInfo _root = Directory.CreateTempSubdirectory("WinOpt-Library-");
    private string PathOf(string name) => Path.GetFullPath(name, _root.FullName);

    private string Write(string name, string data = "")
    {
        var path = PathOf(name);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, data);
        return path;
    }

    private LibraryGame[] Scan(CancellationToken token = default) =>
        GameLibrary.DiscoverFrom([PathOf("Steam")], PathOf("Epic"), [PathOf("XboxGames")], token);

    [Fact]
    public void FollowsSteamLibrariesAndAvoidsAmbiguousExecutables()
    {
        var library = PathOf("Library").Replace(@"\", @"\\");
        Write("Steam/steamapps/libraryfolders.vdf", $"\"libraryfolders\"\n{{\n\"1\"\n{{\n\"path\" \"{library}\"\n}}\n}}");
        Write("Library/steamapps/appmanifest_1.acf", "\"name\" \"Örnek Oyun\"\n\"installdir\" \"demo\"");
        Write("Library/steamapps/appmanifest_2.acf", "\"name\" \"Duplicate\"\n\"installdir\" \"demo\"");
        Write("Library/steamapps/appmanifest_3.acf", "\"name\" \"Missing\"\n\"installdir\" \"missing\"");
        var exe = Write("Library/steamapps/common/demo/Game.exe");
        Write("Library/steamapps/common/demo/unins000.exe");
        var game = Assert.Single(Scan());
        Assert.Equal("Steam", game.Store);
        Assert.Equal(exe, game.Executable);
        Write("Library/steamapps/common/demo/Editor.exe");
        Assert.Null(Assert.Single(Scan()).Executable);
    }

    [Fact]
    public void EpicSkipsBadIncompleteAndOversizedMetadataAndRejectsTraversal()
    {
        var exe = Write("Game/bin/play.exe");
        Write("Epic/play.item", JsonSerializer.Serialize(new { DisplayName = "Örnek", InstallLocation = PathOf("Game"), LaunchExecutable = "bin/play.exe" }));
        Write("Epic/malformed.item", "{");
        Write("Epic/incomplete.item", JsonSerializer.Serialize(new { DisplayName = "Beta", InstallLocation = _root.FullName, bIsIncompleteInstall = true }));
        Write("Epic/large.item", new string(' ', 1024 * 1024) + JsonSerializer.Serialize(new { DisplayName = "Large", InstallLocation = _root.FullName }));
        var game = Assert.Single(Scan());
        Assert.Equal("Örnek", game.Title);
        Assert.Equal(exe, game.Executable);
        Write("Game/outside.exe");
        Write("Epic/play.item", JsonSerializer.Serialize(new { DisplayName = "Demo", InstallLocation = PathOf("Game/bin"), LaunchExecutable = "../outside.exe" }));
        Assert.Null(Assert.Single(Scan()).Executable);
    }

    [Fact]
    public void XboxSupportsConfigAndPlainContentAndSkipsBadXml()
    {
        var exe = Write("XboxGames/Sample/Content/bin/game.exe");
        Write("XboxGames/Sample/Content/MicrosoftGame.config", """
            <Game xmlns="urn:test"><ExecutableList><Executable Name="bin/game.exe"/></ExecutableList>
            <ShellVisuals DefaultDisplayName="Demo"/></Game>
            """);
        Write("XboxGames/Plain/Content/play.exe");
        Write("XboxGames/Broken/Content/MicrosoftGame.config", "<!DOCTYPE Game><Game/>");
        var games = Scan();
        Assert.Equal(2, games.Length);
        Assert.Equal(exe, games.Single(g => g.Title == "Demo").Executable);
        Assert.Contains(games, g => g.Title == "Plain" && g.Store == "Xbox");
    }

    [Fact]
    public void CancellationIsNotSwallowed() =>
        Assert.Throws<OperationCanceledException>(() => Scan(new CancellationToken(true)));

    public void Dispose() => _root.Delete(true);
}
