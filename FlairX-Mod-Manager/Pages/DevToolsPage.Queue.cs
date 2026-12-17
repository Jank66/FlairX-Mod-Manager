using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class DevToolsPage
    {
        private static string DevToolsQueueText(string key) => SharedUtilities.GetTranslation(SharedUtilities.LoadLanguageDictionary(), key);

        private void ShowDevToolSuccess(string message)
        {
            if (App.Current is App app && app.MainWindow is MainWindow mw)
                mw.ShowSuccessInfo(message);
        }

        private void EnqueueDevToolClearGBCookies()
        {
            OperationQueue.Enqueue(DevToolsQueueText("Queue_DevTools_ClearGBCookies"), "", context =>
            {
                Services.CloudflareBypassService.ClearCookies();
                Services.GameBananaProfileService.Invalidate();
                SettingsManager.Current.CommentsLoginPromptDismissed = false;
                SettingsManager.Save();
                try
                {
                    var exePath = System.Diagnostics.Process.GetCurrentProcess().MainModule?.FileName;
                    if (!string.IsNullOrEmpty(exePath))
                    {
                        var cacheDir = exePath + ".WebView2";
                        if (Directory.Exists(cacheDir))
                            Directory.Delete(cacheDir, recursive: true);
                    }
                }
                catch (Exception ex)
                {
                    Logger.LogError("Failed to clear WebView2 cache during cookie clear", ex);
                }
                RefreshDiagnostics();
                ShowDevToolSuccess(DevToolsQueueText("Queue_DevTools_GBCookiesCleared"));
                return Task.CompletedTask;
            }, "devtools-clear-gb-cookies");
        }

        private void EnqueueDevToolClearImageCache()
        {
            OperationQueue.Enqueue(DevToolsQueueText("Queue_DevTools_ClearImageCache"), "", context =>
            {
                ImageCacheManager.ClearAllCaches();
                RefreshDiagnostics();
                ShowDevToolSuccess(DevToolsQueueText("Queue_DevTools_ImageCacheCleared"));
                return Task.CompletedTask;
            }, "devtools-clear-image-cache");
        }

        private void EnqueueDevToolClearCategoryCache()
        {
            OperationQueue.Enqueue(DevToolsQueueText("Queue_DevTools_ClearCategoryCache"), "", context =>
            {
                Services.GameBananaService.ClearCategoryTreeCache();
                ShowDevToolSuccess(DevToolsQueueText("Queue_DevTools_CategoryCacheCleared"));
                return Task.CompletedTask;
            }, "devtools-clear-category-cache");
        }

        private void EnqueueDevToolRebuildModLists()
        {
            OperationQueue.Enqueue(DevToolsQueueText("Queue_DevTools_RebuildModLists"), "", context =>
            {
                ModListManager.RebuildAllLists();
                RefreshDiagnostics();
                ShowDevToolSuccess(DevToolsQueueText("Queue_DevTools_ModListsRebuilt"));
                return Task.CompletedTask;
            }, "devtools-rebuild-mod-lists");
        }

        private void EnqueueDevToolCleanUnusedModJsonFields()
        {
            OperationQueue.Enqueue(DevToolsQueueText("Queue_DevTools_CleanModJson"), "", async context =>
            {
                var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                if (string.IsNullOrEmpty(modsPath) || !Directory.Exists(modsPath))
                {
                    if (App.Current is App app && app.MainWindow is MainWindow mw)
                        mw.ShowErrorInfo(DevToolsQueueText("Queue_DevTools_ModsDirNotFound"));
                    return;
                }

                var validFields = new HashSet<string>
                {
                    "author", "url", "version", "name", "character",
                    "dateChecked", "dateUpdated", "gbChangeDate",
                    "isNSFW", "modBroken", "statusKeeperSync",
                    "syncMethod", "namespaces",
                    "hotkeys", "defaultHotkeys", "favoriteHotkeys"
                };

                var result = await Task.Run(() =>
                {
                    int cleaned = 0, scanned = 0;
                    var modDirs = new List<string>();
                    foreach (var categoryDir in Directory.GetDirectories(modsPath))
                    {
                        if (Directory.Exists(categoryDir))
                            modDirs.AddRange(Directory.GetDirectories(categoryDir));
                    }

                    for (int i = 0; i < modDirs.Count; i++)
                    {
                        context.CancellationToken.ThrowIfCancellationRequested();
                        var modDir = modDirs[i];
                        var modJsonPath = Path.Combine(modDir, "mod.json");
                        if (!File.Exists(modJsonPath)) continue;
                        scanned++;
                        try
                        {
                            using var doc = JsonDocument.Parse(File.ReadAllText(modJsonPath));
                            var root = doc.RootElement;
                            bool hasUnused = false;
                            foreach (var prop in root.EnumerateObject())
                            {
                                if (!validFields.Contains(prop.Name)) { hasUnused = true; break; }
                            }
                            if (!hasUnused) continue;

                            var cleanedData = new Dictionary<string, object?>();
                            foreach (var prop in root.EnumerateObject())
                            {
                                if (validFields.Contains(prop.Name))
                                    cleanedData[prop.Name] = JsonSerializer.Deserialize<object>(prop.Value.GetRawText());
                            }
                            var cleanedJson = JsonSerializer.Serialize(cleanedData, new JsonSerializerOptions { WriteIndented = true });
                            File.WriteAllText(modJsonPath, cleanedJson);
                            cleaned++;
                        }
                        catch (Exception ex)
                        {
                            Logger.LogError($"Error cleaning {modJsonPath}", ex);
                        }
                        if (i % 20 == 0)
                            context.Report(progress: modDirs.Count > 0 ? (double)i / modDirs.Count * 100 : 0);
                    }
                    return (cleaned, scanned);
                }, context.CancellationToken);

                if (App.Current is App app2 && app2.MainWindow is MainWindow mw2)
                {
                    if (result.cleaned > 0)
                        mw2.ShowSuccessInfo(string.Format(
                            DevToolsQueueText("Queue_DevTools_CleanedModJson"),
                            result.cleaned, result.scanned));
                    else
                        mw2.ShowInfoBar("", string.Format(
                            DevToolsQueueText("Queue_DevTools_NoUnusedFields"),
                            result.scanned),
                            Microsoft.UI.Xaml.Controls.InfoBarSeverity.Informational);
                }
                RefreshDiagnostics();
            }, "devtools-clean-mod-json");
        }
    }
}
