using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class StatusKeeperBackupPage
    {
        private void EnqueueCreateStatusKeeperBackup(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_CreateBackup_Label");
            OperationQueue.Enqueue(title, SharedUtilities.GetTranslation(lang, "StatusKeeper_Creating_Backup"),
                async context =>
                {
                    var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                    context.SetCanCancel(false);
                    var result = await Task.Run(() =>
                    {
                        int before = Directory.Exists(modsPath)
                            ? Directory.GetFiles(modsPath, "*.msk", SearchOption.AllDirectories).Length : 0;
                        int backupCount = 0, skipCount = 0;
                        BackupIniFiles(modsPath, ref backupCount, ref skipCount);
                        int after = Directory.Exists(modsPath)
                            ? Directory.GetFiles(modsPath, "*.msk", SearchOption.AllDirectories).Length : 0;
                        return (newBackups: after - before, allBackups: after);
                    });
                    var message = string.Format(
                        SharedUtilities.GetTranslation(lang, "StatusKeeper_CreateBackup_Dialog_Message"),
                        result.newBackups, result.allBackups).Replace("\\n", "\n");
                    if (App.Current is App app && app.MainWindow is MainWindow mw)
                        mw.ShowSuccessInfo(message);
                }, "statuskeeper-backup-create");
        }

        private void EnqueueRestoreStatusKeeperBackup(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_RestoreBackup_Label");
            OperationQueue.Enqueue(title, SharedUtilities.GetTranslation(lang, "StatusKeeper_Restoring"),
                async context =>
                {
                    var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                    context.SetCanCancel(false);
                    var result = await Task.Run(() =>
                    {
                        int restoreCount = 0, skipCount = 0;
                        RestoreFromBackups(modsPath, ref restoreCount, ref skipCount);
                        return (restoreCount, skipCount);
                    });
                    var message = string.Format(
                        SharedUtilities.GetTranslation(lang, "StatusKeeper_RestoreBackup_Dialog_Message"),
                        result.restoreCount, result.skipCount);
                    if (App.Current is App app && app.MainWindow is MainWindow mw)
                        mw.ShowSuccessInfo(message);
                }, "statuskeeper-backup-restore");
        }

        private void EnqueueDeleteStatusKeeperBackups(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_DeleteBackups_Label");
            OperationQueue.Enqueue(title, SharedUtilities.GetTranslation(lang, "StatusKeeper_Deleting"),
                async context =>
                {
                    var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                    context.SetCanCancel(false);
                    int deleteCount = 0;
                    await Task.Run(() => DeleteBackups(modsPath, ref deleteCount));
                    var message = string.Format(
                        SharedUtilities.GetTranslation(lang, "StatusKeeper_DeleteBackups_Dialog_Message"), deleteCount);
                    if (App.Current is App app && app.MainWindow is MainWindow mw)
                        mw.ShowSuccessInfo(message);
                }, "statuskeeper-backup-delete");
        }

        private void EnqueueCheckStatusKeeperBackups(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackup_Label");
            OperationQueue.Enqueue(title, "", async context =>
            {
                var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                var result = await Task.Run(() =>
                {
                    int iniCount = 0, incompleteCount = 0;
                    if (Directory.Exists(modsPath))
                    {
                        var iniFiles = Directory.GetFiles(modsPath, "*.ini", SearchOption.AllDirectories)
                            .Where(f =>
                            {
                                var fileName = Path.GetFileName(f).ToLowerInvariant();
                                return !fileName.Contains("disabled") &&
                                       !fileName.Contains("_lod1.ini") &&
                                       !fileName.Contains("_lod2.ini") &&
                                       !fileName.Contains("_lod");
                            }).ToArray();
                        iniCount = iniFiles.Length;
                        foreach (var ini in iniFiles)
                        {
                            if (!File.Exists(ini + ".msk")) incompleteCount++;
                        }
                    }
                    return (iniCount, incompleteCount);
                });
                string message = string.Format(
                    SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackup_Dialog_Message"),
                    result.iniCount, result.iniCount - result.incompleteCount, result.incompleteCount);
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    mw.ShowInfoBar(
                        SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackup_Dialog_Title"), message,
                        result.incompleteCount > 0
                            ? Microsoft.UI.Xaml.Controls.InfoBarSeverity.Warning
                            : Microsoft.UI.Xaml.Controls.InfoBarSeverity.Success,
                        result.incompleteCount > 0 ? 0 : 5000);
                }
            }, "statuskeeper-backup-check");
        }
    }
}
