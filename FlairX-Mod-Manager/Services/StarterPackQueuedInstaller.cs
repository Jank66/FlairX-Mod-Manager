using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Dialogs;

namespace FlairX_Mod_Manager.Services
{
    public static class StarterPackQueuedInstaller
    {
        
        private static string T(string key)
            => SharedUtilities.GetTranslation(SharedUtilities.LoadLanguageDictionary(), key);

        public static async Task InstallAsync(string gameTag, QueueOperationContext context)
        {
            var token = context.CancellationToken;
            var jobRoot = Path.Combine(PathManager.GetTempDirectory("QueueStarterPack"), Guid.NewGuid().ToString("N"));
            var downloadDir = Path.Combine(jobRoot, "downloads");
            var extractDir = Path.Combine(jobRoot, "extracted");

            try
            {
                var toolId = StarterPackDialog.GetToolId(gameTag);
                if (toolId == null)
                    throw new InvalidOperationException(T("Queue_Error_StarterPackUnavailable"));

                Directory.CreateDirectory(downloadDir);
                Directory.CreateDirectory(extractDir);

                context.Report(T("StarterPack_FetchingInfo"), 0, indeterminate: true);
                var apiUrl = $"https://gamebanana.com/apiv11/Tool/{toolId}?_csvProperties=_aFiles";
                using var response = await SharedHttpClient.Instance.GetAsync(apiUrl, HttpCompletionOption.ResponseHeadersRead, token);
                response.EnsureSuccessStatusCode();
                var json = await response.Content.ReadAsStringAsync(token);

                var files = new List<(string Url, long Size, string FileName)>();
                using (var doc = JsonDocument.Parse(json))
                {
                    if (doc.RootElement.TryGetProperty("_aFiles", out var fileArray))
                    {
                        foreach (var file in fileArray.EnumerateArray())
                        {
                            var url = file.TryGetProperty("_sDownloadUrl", out var u) ? u.GetString() : null;
                            var size = file.TryGetProperty("_nFilesize", out var s) ? s.GetInt64() : 0;
                            var name = file.TryGetProperty("_sFile", out var n) ? n.GetString() : null;
                            if (!string.IsNullOrEmpty(url) && !string.IsNullOrEmpty(name))
                                files.Add((url, size, name));
                        }
                    }
                }

                if (files.Count == 0)
                    throw new InvalidOperationException(T("StarterPack_FetchFailed"));

                long totalSize = files.Sum(f => (long)Math.Max(0, f.Size));
                long totalDownloaded = 0;
                var downloaded = new List<(string Path, string FileName)>();
                for (int i = 0; i < files.Count; i++)
                {
                    token.ThrowIfCancellationRequested();
                    var file = files[i];
                    var safeName = FileNameHelper.SanitizeDownloadFileName(file.FileName, $"starterpack_{i}.zip");
                    var dest = Path.Combine(downloadDir, $"{i}_{Guid.NewGuid():N}_{safeName}");
                    context.Report(
                        string.Format(T("StarterPack_DownloadingFile"),
                            i + 1, files.Count, file.FileName),
                        totalSize > 0 ? (double)totalDownloaded / totalSize * 35 : i * 35.0 / files.Count,
                        indeterminate: totalSize <= 0);

                    using var fileResponse = await SharedHttpClient.Instance.GetAsync(file.Url, HttpCompletionOption.ResponseHeadersRead, token);
                    fileResponse.EnsureSuccessStatusCode();
                    var expected = fileResponse.Content.Headers.ContentLength ?? file.Size;
                    using (var stream = await fileResponse.Content.ReadAsStreamAsync(token))
                    using (var output = new FileStream(dest, FileMode.Create, FileAccess.Write, FileShare.None, 81920, true))
                    {
                        var buffer = new byte[81920];
                        long currentRead = 0;
                        int read;
                        while ((read = await stream.ReadAsync(buffer.AsMemory(0, buffer.Length), token)) > 0)
                        {
                            token.ThrowIfCancellationRequested();
                            await output.WriteAsync(buffer.AsMemory(0, read), token);
                            currentRead += read;
                            double overall = totalSize > 0
                                ? (totalDownloaded + (expected > 0 ? Math.Min(currentRead, expected) * (file.Size > 0 ? (double)file.Size / expected : 1) : currentRead)) / totalSize * 35
                                : 0;
                            context.Report(progress: overall, indeterminate: false);
                        }
                    }
                    totalDownloaded += file.Size > 0 ? file.Size : new FileInfo(dest).Length;
                    downloaded.Add((dest, file.FileName));
                }
                context.Report(progress: 35, indeterminate: false);

                // Extracting into a staging folder keeps the live mod library untouched until all
                // archives have been extracted successfully.
                var archiveKey = StarterPackDialog.GetArchiveKeyForGame(gameTag);
                context.SetCanCancel(false);
                for (int i = 0; i < downloaded.Count; i++)
                {
                    token.ThrowIfCancellationRequested();
                    var (path, fileName) = downloaded[i];
                    int index = i;
                    context.Report(
                        string.Format(T("StarterPack_ExtractingFile"),
                            i + 1, downloaded.Count, fileName),
                        35 + (double)i / downloaded.Count * 55,
                        indeterminate: true);

                    var progress = new Progress<int>(percent =>
                    {
                        double stage = 35 + ((index + Math.Clamp(percent, 0, 100) / 100.0) / downloaded.Count) * 55;
                        context.Report(progress: stage, indeterminate: false);
                    });

                    try
                    {
                        await Task.Run(() =>
                        {
                            if (!string.IsNullOrEmpty(archiveKey))
                                ArchiveHelper.ExtractToDirectory(path, extractDir, archiveKey, progress);
                            else
                                ArchiveHelper.ExtractToDirectory(path, extractDir, progress);
                        }, token);
                    }
                    catch (Exception ex) when (ex is ArchiveEncryptedException || ex.InnerException is ArchiveEncryptedException)
                    {
                        throw new InvalidOperationException(
                            T("Queue_Error_StarterPackPassword"), ex);
                    }
                }

                context.Report(T("StarterPack_Extracting"), 90, indeterminate: true);
                token.ThrowIfCancellationRequested();
                var fullModsPath = PathManager.GetAbsolutePath(AppConstants.GameConfig.GetModsPath(gameTag));
                context.SetCanCancel(false);
                await Task.Run(() =>
                {
                    Directory.CreateDirectory(fullModsPath);
                    FileTreeHelper.CopyDirectory(extractDir, fullModsPath);
                }, token);

                StarterPackDialog.DismissStarterPack(gameTag);

                try
                {
                    if (App.Current is App app && app.MainWindow is MainWindow mw)
                    {
                        await mw.ReloadModsAsync();
                        mw.ShowSuccessInfo(T("StarterPack_Complete"));
                    }
                }
                catch (Exception ex)
                {
                    Logger.LogError("Starter Pack installed but UI reload failed", ex);
                }

                context.Report(progress: 100, indeterminate: false);
            }
            finally
            {
                try
                {
                    if (Directory.Exists(jobRoot))
                        Directory.Delete(jobRoot, true);
                }
                catch (Exception ex)
                {
                    Logger.LogWarning($"Failed to clean starter pack temporary folder: {ex.Message}");
                }
            }
        }
    }
}
