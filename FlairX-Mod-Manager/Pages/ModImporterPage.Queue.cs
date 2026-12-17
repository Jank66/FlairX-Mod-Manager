using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;
using Microsoft.UI.Xaml;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class ModImporterPage
    {
        private void EnqueueQueuedImportScan()
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "ModImporter_ScanFolder");
            var description = SharedUtilities.GetTranslation(lang, "Queue_Stage_Scanning");
            OperationQueue.Enqueue(title, description, async context =>
            {
                _allMods.Clear();
                _autoAssignedMods.Clear();
                _conflicts.Clear();
                ConflictsPanel.Visibility = Visibility.Collapsed;
                ResolvePanel.Visibility = Visibility.Collapsed;
                FoundModsCount.Text = "0";
                AutoAssignedCount.Text = "0";
                NeedsAttentionCount.Text = "0";
                StartScanButton.IsEnabled = false;
                try
                {
                    await ScanAndAnalyzeModsAsync();
                    context.ThrowIfCancellationRequested();
                    FoundModsCount.Text = _allMods.Count.ToString();
                    AutoAssignedCount.Text = _autoAssignedMods.Count.ToString();
                    NeedsAttentionCount.Text = _conflicts.Count.ToString();

                    if (_conflicts.Count > 0)
                    {
                        ConflictsTitle.Text = $"{SharedUtilities.GetTranslation(lang, "ModImporter_Conflicts")} ({_conflicts.Count})";
                        ConflictsPanel.Visibility = Visibility.Visible;
                        ResolvePanel.Visibility = Visibility.Visible;
                    }
                    else
                    {
                        var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                        if (!string.IsNullOrEmpty(modsPath))
                            EnqueueQueuedImport(modsPath);
                    }
                }
                finally
                {
                    StartScanButton.IsEnabled = true;
                }
            }, dedupeKey: "mod-importer-scan");
        }

        private void EnqueueQueuedImport(string modsPath)
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "ModImporter_Title");
            var description = SharedUtilities.GetTranslation(lang, "ModImporter_Copying");
            var snapshot = _autoAssignedMods.Select(m => new
            {
                m.SourcePath,
                m.ModName,
                m.TargetCategory,
                m.ShouldOverwrite
            }).ToList();

            _autoAssignedMods.Clear();
            _conflicts.Clear();
            _selectedSourceFolder = null;
            ProgressPanel.Visibility = Visibility.Collapsed;
            StatusCard.Visibility = Visibility.Collapsed;
            ConflictsPanel.Visibility = Visibility.Collapsed;
            ResolvePanel.Visibility = Visibility.Collapsed;
            SourceFolderPath.Text = SharedUtilities.GetTranslation(lang, "ModImporter_NotSelected");

            OperationQueue.Enqueue(title, description, async context =>
            {
                int success = 0, skipped = 0, failed = 0;
                for (int i = 0; i < snapshot.Count; i++)
                {
                    context.ThrowIfCancellationRequested();
                    var mod = snapshot[i];
                    context.Report(
                        $"{SharedUtilities.GetTranslation(lang, "ModImporter_Copying")} {mod.ModName} ({i + 1}/{snapshot.Count})",
                        snapshot.Count == 0 ? 0 : (double)i / snapshot.Count * 100);
                    context.SetCanCancel(false);
                    try
                    {
                        var categoryDir = Path.Combine(modsPath, mod.TargetCategory);
                        var folderName = GetSourceFolderName(mod.SourcePath);
                        var result = await Task.Run(() => ImportModFolder(
                            mod.SourcePath, categoryDir, folderName, mod.ShouldOverwrite));
                        if (result == ImportResult.Skipped) skipped++;
                        else success++;
                    }
                    catch (OperationCanceledException)
                    {
                        throw;
                    }
                    catch (Exception ex)
                    {
                        Logger.LogError($"Failed to import mod: {mod.ModName}", ex);
                        failed++;
                    }
                    finally
                    {
                        context.SetCanCancel(true);
                    }
                }

                context.Report(progress: 100, indeterminate: false);
                var summary = $"{SharedUtilities.GetTranslation(lang, "ModImporter_ImportComplete")} — " +
                              $"{SharedUtilities.GetTranslation(lang, "Success")}: {success}, " +
                              $"{SharedUtilities.GetTranslation(lang, "Skipped")}: {skipped}, " +
                              $"{SharedUtilities.GetTranslation(lang, "Failed")}: {failed}";
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    if (failed > 0) mw.ShowWarningInfo(summary); else mw.ShowSuccessInfo(summary);
                    await mw.ReloadModsAsync();
                }
            }, dedupeKey: "mod-importer");
        }
    }
}
