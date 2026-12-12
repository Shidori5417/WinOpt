using Microsoft.Win32;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Tests;

public class BackupTests
{
    [Fact]
    public void SnapshotRestoresExistingAndMissingValuesAndKeepsUndoCopy()
    {
        var root = @"Software\WinOptBackupTest-" + Guid.NewGuid().ToString("N");
        var folder = Directory.CreateTempSubdirectory("WinOptBackup-");
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(root);
            key.SetValue("a", 12);
            JsonObject Action(string name) => new() { ["type"]="registry", ["path"]=@"HKCU\" + root,
                ["name"]=name, ["kind"]="DWord", ["value"]=1 };
            var backup = new SettingsBackup([new TweakDef { Id="test", Actions=[Action("a"), Action("b")] }], new(), folder.FullName);
            backup.Save();
            key.SetValue("a", 20);
            key.SetValue("b", 30);
            var snapshot = Assert.Single(backup.Read());
            var diff = backup.Diff(snapshot);
            Assert.Equal(2, diff.Length);
            Assert.Throws<InvalidOperationException>(() => backup.Restore(snapshot, []));
            backup.Restore(snapshot, diff);
            Assert.Equal(12, key.GetValue("a"));
            Assert.Null(key.GetValue("b"));
            Assert.Equal(2, backup.Read().Length);
            snapshot.Values.Add("unknown", new JsonObject());
            Assert.Throws<InvalidDataException>(() => backup.Diff(snapshot));
        }
        finally { Registry.CurrentUser.DeleteSubKeyTree(root, false); folder.Delete(true); }
    }
}
