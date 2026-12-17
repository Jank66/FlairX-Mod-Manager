using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Dialogs
{
    public partial class GameBananaFileExtractionDialog
    {
        private async Task QueueInstallFromDialogAsync()
        {
            var category = _categoryComboBox.Text.Trim();
            var cleanModName = SanitizeFileName(_modNameTextBox.Text.Trim());
            var categoryFolder = SanitizeCategoryName(category);
            var request = new GameBananaInstallRequest
            {
                Files = _selectedFiles
                    .Where(f => f.IsSelected)
                    .Select(f => new GameBananaQueuedFile { FileName = f.FileName, DownloadUrl = f.DownloadUrl })
                    .ToList(),
                ModName = _modName.Trim(),
                FolderName = cleanModName,
                CategoryName = category,
                CategoryFolder = categoryFolder,
                ProfileUrl = _modProfileUrl,
                AuthorName = _authorName,
                ModId = _modId,
                DateUpdatedTimestamp = _dateUpdatedTimestamp,
                Version = _version,
                IsNSFW = _isNSFW,
                DownloadPreviews = _downloadPreviews,
                CleanInstall = _cleanInstall,
                CreateBackup = _createBackup,
                KeepPreviews = _keepPreviews,
                CombinePreviews = _combinePreviews
            };

            string? prepareDirectory = null;
            try
            {
                var hasScreenshots = _previewMedia?.Images?.Any(img => img.Type == "screenshot") == true;
                if (request.DownloadPreviews && hasScreenshots)
                {
                    prepareDirectory = Path.Combine(
                        PathManager.GetTempDirectory("QueuePrepare"),
                        Guid.NewGuid().ToString("N"));
                    Directory.CreateDirectory(prepareDirectory);
                    request.PrepareDirectory = prepareDirectory;

                    if (request.CombinePreviews)
                    {
                        var existingPath = _existingModPathForPreviewsOnly;
                        if (string.IsNullOrEmpty(existingPath) || !Directory.Exists(existingPath))
                        {
                            existingPath = GameBananaQueuedInstaller.FindInstalledModPath(
                                request.ProfileUrl, request.ModId, categoryFolder, cleanModName);
                        }

                        if (!string.IsNullOrEmpty(existingPath) && Directory.Exists(existingPath))
                        {
                            foreach (var file in Directory.GetFiles(existingPath))
                            {
                                if (!GameBananaQueuedInstaller.IsPreviewOrMinitileImage(file))
                                    continue;
                                File.Copy(file, Path.Combine(prepareDirectory, Path.GetFileName(file)), true);
                            }
                        }
                    }

                    // The normal preview downloader fills the staging folder and keeps showing
                    // its existing progress in the dialog; the archive itself is not downloaded here.
                    await DownloadPreviewImagesAsync(prepareDirectory);
                }

                // The options dialog is finished. Crop inspection panels appear next.
                Hide();

                if (!string.IsNullOrEmpty(prepareDirectory) &&
                    Directory.Exists(prepareDirectory) &&
                    Directory.EnumerateFiles(prepareDirectory, "*", SearchOption.AllDirectories).Any())
                {
                    var optimized = await OptimizePreparedPreviewsAsync(prepareDirectory);
                    if (!optimized)
                    {
                        GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                        return;
                    }
                }

                var queuedText = SharedUtilities.GetTranslation(
                    SharedUtilities.LoadLanguageDictionary(), "Queue_Queued");
                var dedupeKey = $"gamebanana-install:{request.ProfileUrl ?? request.ModId.ToString()}";

                OperationQueue.Enqueue(
                    request.ModName,
                    queuedText,
                    context => GameBananaQueuedInstaller.InstallAsync(request, context),
                    dedupeKey,
                    onDiscard: () => GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory));
            }
            catch (OperationCanceledException)
            {
                GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                Hide();
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                    mw.ShowWarningInfo(SharedUtilities.GetTranslation(
                        SharedUtilities.LoadLanguageDictionary("GameBananaBrowser"), "ArchivePassword_Cancelled"));
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to prepare queued GameBanana install", ex);
                GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                Hide();
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    var message = SharedUtilities.GetTranslation(
                        SharedUtilities.LoadLanguageDictionary("GameBananaBrowser"), "InstallationFailed");
                    mw.ShowErrorInfo(string.Format(message, ex.Message));
                }
            }
        }

        private async Task<bool> OptimizePreparedPreviewsAsync(string prepareDirectory)
        {
            try
            {
                ImageOptimizationService.ResetCancellation();
                var context = ImageOptimizationService.GetOptimizationContext(OptimizationTrigger.GameBananaDownload);
                context.Reoptimize = false;
                await ImageOptimizationService.ProcessModPreviewImagesAsync(prepareDirectory, context);
                return true;
            }
            catch (OperationCanceledException)
            {
                Logger.LogInfo($"Queued install preview preparation cancelled for: {prepareDirectory}");
                return false;
            }
        }

        private async Task QueuePreviewOnlyFromDialogAsync()
        {
            var category = _categoryComboBox.Text.Trim();
            if (string.IsNullOrWhiteSpace(category)) category = "Characters";
            var cleanModName = SanitizeFileName(_modNameTextBox.Text.Trim());
            var categoryFolder = SanitizeCategoryName(category);
            var request = new GameBananaInstallRequest
            {
                ModName = _modName.Trim(),
                FolderName = cleanModName,
                CategoryName = category,
                CategoryFolder = categoryFolder,
                ProfileUrl = _modProfileUrl,
                AuthorName = _authorName,
                ModId = _modId,
                DateUpdatedTimestamp = _dateUpdatedTimestamp,
                Version = _version,
                IsNSFW = _isNSFW,
                DownloadPreviews = true,
                KeepPreviews = true,
                CombinePreviews = false,
                PreviewOnly = true
            };

            string? prepareDirectory = null;
            try
            {
                var hasScreenshots = _previewMedia?.Images?.Any(img => img.Type == "screenshot") == true;
                if (hasScreenshots)
                {
                    prepareDirectory = Path.Combine(
                        PathManager.GetTempDirectory("QueuePrepare"),
                        Guid.NewGuid().ToString("N"));
                    Directory.CreateDirectory(prepareDirectory);
                    request.PrepareDirectory = prepareDirectory;
                    await DownloadPreviewImagesAsync(prepareDirectory);
                }

                Hide();
                if (!string.IsNullOrEmpty(prepareDirectory) && Directory.Exists(prepareDirectory))
                {
                    var optimized = await OptimizePreparedPreviewsAsync(prepareDirectory);
                    if (!optimized)
                    {
                        GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                        return;
                    }
                }

                var queuedText = SharedUtilities.GetTranslation(
                    SharedUtilities.LoadLanguageDictionary(), "Queue_Queued");
                OperationQueue.Enqueue(
                    request.ModName,
                    queuedText,
                    context => GameBananaQueuedInstaller.InstallAsync(request, context),
                    $"gamebanana-previews:{request.ProfileUrl ?? request.ModId.ToString()}",
                    onDiscard: () => GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory));
            }
            catch (OperationCanceledException)
            {
                GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                Hide();
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to prepare queued preview download", ex);
                GameBananaQueuedInstaller.DeletePrepareDirectory(prepareDirectory);
                Hide();
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                    mw.ShowErrorInfo(ex.Message);
            }
        }
    }
}
