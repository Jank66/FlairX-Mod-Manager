using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class GBAuthorUpdatePage
    {
        private void EnqueueUpdateAllData(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "FetchAuthorsButton");
            var description = SharedUtilities.GetTranslation(lang, "UpdateInProgress");
            OperationQueue.Enqueue(title, description, async context =>
            {
                var progress = new Progress<(int current, int total)>(p =>
                    context.Report(progress: p.total > 0 ? (double)p.current / p.total * 100 : 0));
                var result = await GameBananaAutoUpdateService.FetchAllDataAsync(
                    context.CancellationToken, silent: false, progress: progress);
                context.ThrowIfCancellationRequested();

                SettingsManager.Current.GameBananaLastAutoUpdate = DateTime.Now;
                SettingsManager.Save();
                try { UpdateLastRunText(); } catch { }

                string summary = string.Format(
                    SharedUtilities.GetTranslation(lang, "TotalChecked"),
                    result.success + result.failed + result.skipped) + " — " +
                    string.Format(SharedUtilities.GetTranslation(lang, "SuccessCount"), result.success) + ", " +
                    string.Format(SharedUtilities.GetTranslation(lang, "SkippedCount"), result.skipped) + ", " +
                    $"{SharedUtilities.GetTranslation(lang, "Failed")}: {result.failed}";

                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    if (result.failed > 0) mw.ShowWarningInfo(summary);
                    else mw.ShowSuccessInfo(SharedUtilities.GetTranslation(lang, "UpdateSuccess"));
                    await mw.ReloadModsAsync();
                }
            }, "gbauthor-update-all-data");
        }

        private void EnqueueFetchPreviews(Dictionary<string, string> lang, bool fetchAll, bool combinePreviews)
        {
            var titleKey = fetchAll ? "FetchAllPreviewsButton" : "FetchMissingPreviewsButton";
            var title = SharedUtilities.GetTranslation(lang, titleKey);
            var description = SharedUtilities.GetTranslation(lang, "UpdateInProgress");
            OperationQueue.Enqueue(title, description, async context =>
            {
                void OnProgress() =>
                    context.Report(_currentProcessingMod, _progressValue * 100);

                ProgressChanged += OnProgress;
                using var registration = context.CancellationToken.Register(ImageOptimizationService.RequestCancellation);
                using var linkedCts = System.Threading.CancellationTokenSource.CreateLinkedTokenSource(context.CancellationToken);
                try
                {
                    context.ThrowIfCancellationRequested();
                    ImageOptimizationService.ResetCancellation();
                    if (fetchAll)
                    {
                        _ctsAllPreviews = linkedCts;
                        _isFetchingAllPreviews = true;
                    }
                    else
                    {
                        _ctsMissingPreviews = linkedCts;
                        _isFetchingMissingPreviews = true;
                    }
                    lock (_lockObject)
                    {
                        _success = 0; _fail = 0; _skip = 0;
                        _skippedMods.Clear();
                        _failedMods.Clear();
                        _progressValue = 0;
                        _totalMods = 0;
                    }
                    await FetchPreviewsAsync(linkedCts.Token, fetchAll, combinePreviews);
                    linkedCts.Token.ThrowIfCancellationRequested();
                }
                finally
                {
                    ProgressChanged -= OnProgress;
                    if (fetchAll)
                    {
                        _isFetchingAllPreviews = false;
                        if (ReferenceEquals(_ctsAllPreviews, linkedCts)) _ctsAllPreviews = null;
                    }
                    else
                    {
                        _isFetchingMissingPreviews = false;
                        if (ReferenceEquals(_ctsMissingPreviews, linkedCts)) _ctsMissingPreviews = null;
                    }
                }
            }, $"gbauthor-previews-{(fetchAll ? "all" : "missing")}-{combinePreviews}");
        }

        private void EnqueueCreateCategoryFolders(Dictionary<string, string> lang, string gameTag)
        {
            var title = SharedUtilities.GetTranslation(lang, "CreateCategoryFoldersButton");
            var description = SharedUtilities.GetTranslation(lang, "UpdateInProgress");
            OperationQueue.Enqueue(title, description, async context =>
            {
                void OnProgress() =>
                    context.Report(_currentProcessingMod, _progressValue * 100);

                ProgressChanged += OnProgress;
                try
                {
                    context.ThrowIfCancellationRequested();
                    lock (_lockObject)
                    {
                        _success = 0; _fail = 0; _skip = 0;
                        _skippedMods.Clear();
                        _failedMods.Clear();
                        _progressValue = 0;
                        _totalMods = 0;
                        _currentProcessingMod = "";
                    }
                    await CreateCategoryFoldersAsync(gameTag, context.CancellationToken);
                    context.ThrowIfCancellationRequested();
                }
                finally
                {
                    ProgressChanged -= OnProgress;
                }
            }, "gbauthor-category-folders");
        }
    }
}
