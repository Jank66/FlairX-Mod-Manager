using System;
using System.IO;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class ModGridPage
    {
        private bool _queuedDragDropExecution;

        private void EnqueueRegenerateMinitile(string modDirectory, string fullModPath)
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "ContextMenu_RegenerateMinitile");
            OperationQueue.Enqueue(title, modDirectory, async context =>
            {
                try
                {
                    context.Report(title, indeterminate: true);
                    var ext = SettingsManager.GetImageExtension();
                    var filesToDelete = new[]
                    {
                        Path.Combine(fullModPath, $"minitile{ext}"),
                        Path.Combine(fullModPath, "minitile.jpg"),
                        Path.Combine(fullModPath, "minitile.webp"),
                        Path.Combine(fullModPath, $"minitile-wide{ext}"),
                        Path.Combine(fullModPath, "minitile-wide.jpg"),
                        Path.Combine(fullModPath, "minitile-wide.webp")
                    };
                    foreach (var file in filesToDelete)
                        if (File.Exists(file)) File.Delete(file);

                    ImageOptimizationService.ResetCancellation();
                    using var registration = context.CancellationToken.Register(ImageOptimizationService.RequestCancellation);
                    context.ThrowIfCancellationRequested();
                    await ImageOptimizationService.ProcessModPreviewImagesAsync(
                        fullModPath, Models.OptimizationMode.Standard);
                    context.ThrowIfCancellationRequested();

                    await Task.Delay(300);
                    RefreshModTileImage(fullModPath);
                    Logger.LogInfo($"Regenerated minitile for mod: {modDirectory}");
                }
                catch (OperationCanceledException)
                {
                    throw;
                }
                catch (Exception ex)
                {
                    Logger.LogError("Failed to regenerate minitile", ex);
                    await ShowErrorDialog(SharedUtilities.GetTranslation(
                        SharedUtilities.LoadLanguageDictionary(), "Notify_RegenerateMinitileFailed"));
                    throw;
                }
            }, $"regenerate-minitile:{fullModPath}");
        }

        private void EnqueueRegenerateCategoryThumbnails(string categoryName, string categoryPath)
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "ContextMenu_RegenerateThumbnails");
            OperationQueue.Enqueue(title, categoryName, async context =>
            {
                try
                {
                    context.Report(title, indeterminate: true);
                    ImageOptimizationService.ResetCancellation();
                    using var registration = context.CancellationToken.Register(ImageOptimizationService.RequestCancellation);
                    context.ThrowIfCancellationRequested();
                    await ImageOptimizationService.ProcessCategoryPreviewAsync(
                        categoryPath, Models.OptimizationMode.CategoryFull);
                    context.ThrowIfCancellationRequested();

                    await Task.Delay(500);
                    if (CurrentViewMode == ViewMode.Categories && _currentCategory == null)
                        LoadCategories();
                    Logger.LogInfo($"Regenerated thumbnails for category: {categoryName}");
                }
                catch (OperationCanceledException)
                {
                    throw;
                }
                catch (Exception ex)
                {
                    Logger.LogError("Failed to regenerate category thumbnails", ex);
                    await ShowErrorDialog(SharedUtilities.GetTranslation(
                        SharedUtilities.LoadLanguageDictionary(), "Notify_RegenerateThumbnailsFailed"));
                    throw;
                }
            }, $"regenerate-category-thumbnails:{categoryPath}");
        }
    }
}
