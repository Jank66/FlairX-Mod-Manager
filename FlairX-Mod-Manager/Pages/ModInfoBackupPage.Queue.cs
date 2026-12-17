using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class ModInfoBackupPage
    {
        private void EnqueueCreateBackups()
        {
            var lang = SharedUtilities.LoadLanguageDictionary("ModInfoBackup");
            var title = SharedUtilities.GetTranslation(lang, "ModInfoBackup_CreateTitle");
            var desc = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Creating");
            OperationQueue.Enqueue(title, desc, async context =>
            {
                var progress = new Progress<(int current, int total)>(value =>
                    context.Report(progress: value.total > 0 ? (double)value.current / value.total * 100 : 0));
                int count = await Task.Run(
                    () => CreateAllBackups(context.CancellationToken, progress),
                    context.CancellationToken);
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    mw.ShowSuccessInfo(string.Format(
                        SharedUtilities.GetTranslation(lang, "ModInfoBackup_BackupComplete"), count));
                }
                UpdateBackupInfo();
            }, "modinfo-backup-create");
        }

        private void EnqueueRestoreBackup(int backupNum, Dictionary<string, string> lang)
        {
            var title = string.Format(
                SharedUtilities.GetTranslation(lang, "ModInfoBackup_Restore"), backupNum);
            var desc = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Restoring");
            OperationQueue.Enqueue(title, desc, async context =>
            {
                context.SetCanCancel(false);
                var progress = new Progress<(int current, int total)>(value =>
                    context.Report(progress: value.total > 0 ? (double)value.current / value.total * 100 : 0));
                int count = await Task.Run(() => RestoreAllBackups(backupNum, progress));
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    mw.ShowSuccessInfo(string.Format(
                        SharedUtilities.GetTranslation(lang, "ModInfoBackup_RestoreComplete"), backupNum, count));
                    mw.CurrentModGridPage?.RefreshAfterModInstalled();
                }
                UpdateBackupInfo();
            }, $"modinfo-backup-restore-{backupNum}");
        }

        private void EnqueueDeleteBackup(int backupNum, Dictionary<string, string> lang)
        {
            var title = string.Format(
                SharedUtilities.GetTranslation(lang, "ModInfoBackup_Delete"), backupNum);
            var desc = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Deleting");
            OperationQueue.Enqueue(title, desc, async context =>
            {
                context.SetCanCancel(false);
                var progress = new Progress<(int current, int total)>(value =>
                    context.Report(progress: value.total > 0 ? (double)value.current / value.total * 100 : 0));
                int count = await Task.Run(() => DeleteAllBackups(backupNum, progress));
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    mw.ShowSuccessInfo(string.Format(
                        SharedUtilities.GetTranslation(lang, "ModInfoBackup_DeleteComplete"), backupNum, count));
                }
                UpdateBackupInfo();
            }, $"modinfo-backup-delete-{backupNum}");
        }
    }
}
