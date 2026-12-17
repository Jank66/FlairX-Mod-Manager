using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Models;

namespace FlairX_Mod_Manager.Services
{
    public sealed class GameBananaQueuedFile
    {
        public string FileName { get; init; } = "";
        public string DownloadUrl { get; init; } = "";
    }

    /// <summary>
    /// Immutable snapshot of the options selected in the GameBanana install dialog.
    /// The background job must never depend on the dialog after this object is built.
    /// </summary>
    public sealed class GameBananaInstallRequest
    {
        public List<GameBananaQueuedFile> Files { get; init; } = new();
        public string ModName { get; init; } = "";
        public string FolderName { get; init; } = "";
        public string CategoryName { get; init; } = "";
        public string CategoryFolder { get; init; } = "";
        public string? ProfileUrl { get; init; }
        public string AuthorName { get; init; } = "unknown";
        public int ModId { get; init; }
        public long DateUpdatedTimestamp { get; init; }
        public string? Version { get; init; }
        public bool IsNSFW { get; init; }
        public bool DownloadPreviews { get; init; }
        public bool CleanInstall { get; init; }
        public bool CreateBackup { get; init; }
        public bool KeepPreviews { get; init; }
        public bool CombinePreviews { get; init; }
        public bool PreviewOnly { get; init; }
        public string? PrepareDirectory { get; set; }
    }

    public static class GameBananaQueuedInstaller
    {
        private static readonly string[] PreviewImageExtensions = { ".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif" };

        
        private static string GbT(string key)
            => SharedUtilities.GetTranslation(SharedUtilities.LoadLanguageDictionary("GameBananaBrowser"), key);

        private static string QueueT(string key)
            => SharedUtilities.GetTranslation(SharedUtilities.LoadLanguageDictionary(), key);
        public static bool IsPreviewOrMinitileImage(string path)
        {
            var name = Path.GetFileName(path).ToLowerInvariant();
            return (name.StartsWith("preview") || name.StartsWith("minitile")) &&
                   PreviewImageExtensions.Contains(Path.GetExtension(name));
        }

        public static void DeletePrepareDirectory(string? path)
        {
            if (string.IsNullOrEmpty(path))
                return;
            try
            {
                var full = Path.GetFullPath(path);
                var tempRoot = Path.GetFullPath(PathManager.GetTempDirectory("QueuePrepare"));
                if (full.StartsWith(tempRoot, StringComparison.OrdinalIgnoreCase) && Directory.Exists(full))
                    Directory.Delete(full, true);
            }
            catch (Exception ex)
            {
                Logger.LogWarning($"Failed to clean queued install preparation: {ex.Message}");
            }
        }

        /// <summary>
        /// Returns the installed mod folder whose mod.json points to this GameBanana profile URL.
        /// </summary>
        public static string? FindInstalledModPath(string? profileUrl, int modId, string categoryFolder, string folderName)
        {
            var modsRoot = SettingsManager.GetCurrentXXMIModsDirectory();
            if (string.IsNullOrEmpty(modsRoot) || !Directory.Exists(modsRoot))
                return null;

            var categoryPath = Path.Combine(modsRoot, categoryFolder);
            var candidate = FindExistingByFolderName(categoryPath, folderName);
            if (candidate != null && MatchesProfile(candidate, profileUrl, modId))
                return candidate;

            if (string.IsNullOrEmpty(profileUrl) && modId <= 0)
                return null;

            try
            {
                foreach (var category in Directory.GetDirectories(modsRoot))
                {
                    foreach (var modDir in Directory.GetDirectories(category))
                    {
                        if (MatchesProfile(modDir, profileUrl, modId))
                            return modDir;
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to search installed GameBanana mods", ex);
            }
            return null;
        }

        private static string? FindExistingByFolderName(string categoryPath, string folderName)
        {
            if (!Directory.Exists(categoryPath) || string.IsNullOrEmpty(folderName))
                return null;
            var exact = Path.Combine(categoryPath, folderName);
            if (Directory.Exists(exact)) return exact;
            var disabled = Path.Combine(categoryPath, "DISABLED_" + folderName);
            if (Directory.Exists(disabled)) return disabled;
            return null;
        }

        private static bool MatchesProfile(string modDir, string? profileUrl, int modId)
        {
            var modJson = Path.Combine(modDir, "mod.json");
            if (!File.Exists(modJson))
                return false;
            try
            {
                using var doc = JsonDocument.Parse(FileAccessQueue.ReadAllText(modJson));
                if (!doc.RootElement.TryGetProperty("url", out var urlProp))
                    return false;
                var existingUrl = urlProp.GetString() ?? "";
                if (!string.IsNullOrEmpty(profileUrl) &&
                    string.Equals(existingUrl.TrimEnd('/'), profileUrl.TrimEnd('/'), StringComparison.OrdinalIgnoreCase))
                    return true;
                if (modId > 0)
                    return GameBananaService.ExtractModIdFromUrl(existingUrl) == modId;
            }
            catch
            {
                // A broken mod.json is not a reason to fail the whole operation.
            }
            return false;
        }

        private static string NewInstallDirectory(string categoryPath, string folderName)
        {
            Directory.CreateDirectory(categoryPath);
            var basePath = Path.Combine(categoryPath, "DISABLED_" + folderName);
            var path = basePath;
            int suffix = 1;
            while (Directory.Exists(path))
                path = $"{basePath}_{suffix++}";
            return path;
        }

        public static async Task InstallAsync(GameBananaInstallRequest request, QueueOperationContext context)
        {
            var token = context.CancellationToken;
            var jobRoot = Path.Combine(PathManager.GetTempDirectory("QueueInstall"), Guid.NewGuid().ToString("N"));
            var downloadDir = Path.Combine(jobRoot, "downloads");
            var workDir = Path.Combine(jobRoot, "work");
            var extractRoot = Path.Combine(jobRoot, "extract");
            bool completed = false;
            bool cancelled = false;

            try
            {
                if (string.IsNullOrEmpty(request.ModName))
                    throw new InvalidOperationException(QueueT("Queue_Error_MissingModName"));

                context.Report(GbT("ExtractPreparing"), 0, indeterminate: true);

                var modsRoot = SettingsManager.GetCurrentXXMIModsDirectory();
                if (string.IsNullOrEmpty(modsRoot))
                    throw new InvalidOperationException(QueueT("Queue_Error_NoModsDirectory"));

                string? existingPath = null;
                await Task.Run(() =>
                {
                    existingPath = FindInstalledModPath(request.ProfileUrl, request.ModId, request.CategoryFolder, request.FolderName);
                    Directory.CreateDirectory(downloadDir);
                    Directory.CreateDirectory(workDir);
                    Directory.CreateDirectory(extractRoot);
                }, token);

                bool isUpdate = !string.IsNullOrEmpty(existingPath) && Directory.Exists(existingPath);
                string targetPath;
                string categoryFolder;
                if (isUpdate)
                {
                    targetPath = existingPath!;
                    categoryFolder = Path.GetFileName(Path.GetDirectoryName(targetPath)) ?? request.CategoryFolder;
                }
                else
                {
                    categoryFolder = request.CategoryFolder;
                    var categoryPath = Path.Combine(modsRoot, categoryFolder);
                    targetPath = NewInstallDirectory(categoryPath, request.FolderName);
                }

                // Work on a copy of the old mod. The live mod stays untouched until the final swap.
                if (isUpdate)
                {
                    context.Report(GbT("ExtractPreparing"), 1, indeterminate: true);
                    await Task.Run(() => FileTreeHelper.CopyDirectory(existingPath!, workDir, token), token);
                }

                if (request.PreviewOnly)
                {
                    context.ThrowIfCancellationRequested();
                    context.Report(GbT("ExtractPreparing"), 40, indeterminate: true);
                    if (!string.IsNullOrEmpty(request.PrepareDirectory) && Directory.Exists(request.PrepareDirectory))
                    {
                        await Task.Run(() =>
                        {
                            if (request.DownloadPreviews && !request.CombinePreviews)
                                DeletePreviewFiles(workDir);
                            FileTreeHelper.CopyDirectory(request.PrepareDirectory, workDir);
                        }, token);
                    }
                    if (!isUpdate)
                        await CreateOrUpdateModJsonAsync(request, workDir, categoryFolder);

                    context.SetCanCancel(false);
                    context.Report(QueueT("Queue_Stage_FinalizingPreviews"), 95, indeterminate: true);
                    var previewFinalPath = await CommitAsync(workDir, targetPath, isUpdate, modsRoot, request, context);
                    completed = true;
                    context.Report(progress: 100, indeterminate: false);
                    await RefreshAfterInstallAsync(previewFinalPath);
                    return;
                }

                // Download all selected files first.
                var filesToDownload = request.Files.ToList();
                if (filesToDownload.Count == 0)
                    throw new InvalidOperationException(QueueT("Queue_Error_NoFilesSelected"));

                var downloadedFiles = new List<(string filePath, string fileName)>();
                var usedNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                for (int i = 0; i < filesToDownload.Count; i++)
                {
                    token.ThrowIfCancellationRequested();
                    var file = filesToDownload[i];
                    var description = string.Format(GbT("DownloadingFile"),
                        file.FileName, i + 1, filesToDownload.Count);
                    double fileStart = (double)i / filesToDownload.Count * 35;
                    double fileRange = 35.0 / filesToDownload.Count;
                    context.Report(description, fileStart, indeterminate: false);

                    var safeFileName = FileNameHelper.SanitizeDownloadFileName(file.FileName, $"download_{i + 1}");
                    if (!usedNames.Add(safeFileName))
                    {
                        safeFileName = $"{Path.GetFileNameWithoutExtension(safeFileName)}_{i + 1}{Path.GetExtension(safeFileName)}";
                        usedNames.Add(safeFileName);
                    }

                    var destPath = Path.Combine(downloadDir, safeFileName);
                    var progress = new Progress<double>(value =>
                        context.Report(progress: fileStart + Math.Clamp(value, 0, 100) / 100.0 * fileRange));
                    var ok = await GameBananaService.DownloadFileAsync(file.DownloadUrl, destPath, progress, token);
                    token.ThrowIfCancellationRequested();
                    if (!ok || !File.Exists(destPath))
                        throw new InvalidOperationException(string.Format(GbT("FailedToDownload"), file.FileName));

                    downloadedFiles.Add((destPath, safeFileName));
                }
                context.Report(progress: 35, indeterminate: false);

                // Backup of the old version. It becomes a zip inside the mod folder like the dialog flow.
                if (request.CreateBackup && isUpdate)
                {
                    context.Report(GbT("ExtractCreatingBackup"), 36, indeterminate: true);
                    await Task.Run(() => CreateBackup(workDir), token);
                    context.Report(progress: 42, indeterminate: false);
                }

                // Clean install modifies only the working copy.
                if (request.CleanInstall)
                {
                    token.ThrowIfCancellationRequested();
                    context.Report(GbT("ExtractCleaningOldFiles"), 44, indeterminate: true);
                    await Task.Run(() => CleanModFolder(workDir, request.KeepPreviews), token);
                    context.Report(progress: 48, indeterminate: false);
                }

                token.ThrowIfCancellationRequested();
                context.SetCanCancel(false);
                context.Report(GbT("ExtractExtractingFiles"), 50, indeterminate: true);
                await ExtractAndInstallFilesAsync(downloadedFiles, workDir, extractRoot, context);

                // If extraction was long, cancellation has been disabled for that stage. Allow it again
                // for the (rollback-safe) preview merge step.
                context.SetCanCancel(true);
                token.ThrowIfCancellationRequested();

                // Put the previews cropped before queueing into the working copy. They are copied last,
                // so an archive that contains preview files cannot overwrite the user's crop choices.
                if (!string.IsNullOrEmpty(request.PrepareDirectory) && Directory.Exists(request.PrepareDirectory))
                {
                    await Task.Run(() =>
                    {
                        if (request.DownloadPreviews && !request.CombinePreviews)
                            DeletePreviewFiles(workDir);
                        FileTreeHelper.CopyDirectory(request.PrepareDirectory, workDir);
                    }, token);
                }
                else if (request.DownloadPreviews && !request.CombinePreviews)
                {
                    context.Report(progress: 88, indeterminate: false);
                    await Task.Run(() => DeletePreviewFiles(workDir), token);
                }

                context.Report(GbT("ExtractPreparing"), 92, indeterminate: true);
                await CreateOrUpdateModJsonAsync(request, workDir, categoryFolder);

                token.ThrowIfCancellationRequested();

                // From here on the swap is a critical section: a cancel button would not be able to
                // make it safer, so it is disabled until the operation is complete.
                context.SetCanCancel(false);
                context.Report(QueueT("Queue_Stage_FinalizingInstall"), 95, indeterminate: true);
                var finalPath = await CommitAsync(workDir, targetPath, isUpdate, modsRoot, request, context);
                completed = true;

                context.Report(progress: 100, indeterminate: false);

                await RefreshAfterInstallAsync(finalPath);
            }
            catch (OperationCanceledException)
            {
                cancelled = true;
                throw;
            }
            finally
            {
                try
                {
                    if (Directory.Exists(jobRoot))
                        Directory.Delete(jobRoot, true);
                }
                catch (Exception cleanupEx)
                {
                    Logger.LogWarning($"Failed to clean queued install temp folder: {cleanupEx.Message}");
                }

                if (completed || cancelled)
                    DeletePrepareDirectory(request.PrepareDirectory);
            }
        }

        private static async Task RefreshAfterInstallAsync(string finalPath)
        {
            try
            {
                ModListManager.UpsertModFromFolder(finalPath);
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                {
                    mw.CurrentModGridPage?.RefreshAfterModInstalled();
                    mw.RefreshGameBananaBrowserInstallationStatus();
                    var displayName = Path.GetFileName(finalPath);
                    if (displayName.StartsWith("DISABLED_", StringComparison.OrdinalIgnoreCase))
                        displayName = displayName.Substring(9);
                    mw.ShowSuccessInfo(displayName);
                }
            }
            catch (Exception uiEx)
            {
                // The files are installed; a UI refresh problem must not turn a successful install
                // into a failed queue entry.
                Logger.LogError("Queued install succeeded but the UI refresh failed", uiEx);
            }
            await Task.CompletedTask;
        }

        private static async Task ExtractAndInstallFilesAsync(
            List<(string filePath, string fileName)> downloadedFiles,
            string workDir,
            string extractRoot,
            QueueOperationContext context)
        {
            var archives = downloadedFiles.Where(f => IsArchiveFileName(f.fileName)).ToList();
            var singleArchive = downloadedFiles.Count == 1 && archives.Count == 1;
            int archiveIndex = 0;

            foreach (var (filePath, fileName) in downloadedFiles)
            {
                context.ThrowIfCancellationRequested();
                if (!IsArchiveFileName(fileName))
                {
                    await Task.Run(() => CopyFileInto(filePath, workDir, fileName), context.CancellationToken);
                    continue;
                }

                archiveIndex++;
                var destination = singleArchive
                    ? workDir
                    : Path.Combine(workDir, FileNameHelper.SanitizeFileName(Path.GetFileNameWithoutExtension(fileName)));
                var tempExtract = Path.Combine(extractRoot, Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(tempExtract);

                try
                {
                    int current = archiveIndex;
                    int total = archives.Count;
                    var progress = new Progress<int>(percent =>
                    {
                        double stageStart = 50;
                        double stageRange = 36;
                        double fraction = total > 0
                            ? ((current - 1) + Math.Clamp(percent, 0, 100) / 100.0) / total
                            : 0;
                        context.Report(
                            string.Format(GbT("ExtractingProgress"),
                                Math.Clamp(percent, 0, 100), 100),
                            stageStart + fraction * stageRange);
                    });

                    await Task.Run(() =>
                    {
                        try
                        {
                            ArchiveHelper.ExtractToDirectory(filePath, tempExtract, progress);
                        }
                        catch (Exception ex) when (ex is ArchiveEncryptedException || ex.InnerException is ArchiveEncryptedException)
                        {
                    throw new InvalidOperationException(
                        QueueT("Queue_Error_PasswordProtectedArchive"), ex);
                        }
                    }, context.CancellationToken);

                    context.ThrowIfCancellationRequested();

                    // Unwrap a single top-level folder, exactly like the normal install flow.
                    var sourceDir = tempExtract;
                    var topLevel = Directory.GetFileSystemEntries(tempExtract);
                    if (topLevel.Length == 1 && Directory.Exists(topLevel[0]))
                        sourceDir = topLevel[0];

                    await Task.Run(() => FileTreeHelper.CopyDirectory(sourceDir, destination, context.CancellationToken), context.CancellationToken);
                }
                finally
                {
                    try { if (Directory.Exists(tempExtract)) Directory.Delete(tempExtract, true); }
                    catch (Exception ex) { Logger.LogWarning($"Failed to clean extraction temp folder: {ex.Message}"); }
                }
            }
            context.Report(progress: 86, indeterminate: false);
        }

        private static bool IsArchiveFileName(string fileName)
        {
            var ext = Path.GetExtension(fileName).ToLowerInvariant();
            return ext is ".zip" or ".rar" or ".7z" or ".tar" or ".gz" or ".bz2" or ".xz"
                or ".tgz" or ".tar.gz" or ".tar.bz2" or ".tar.xz";
        }

        private static void CopyFileInto(string sourceFile, string destDir, string fileName)
        {
            Directory.CreateDirectory(destDir);
            File.Copy(sourceFile, Path.Combine(destDir, fileName), true);
        }

        private static void CreateBackup(string modDir)
        {
            try
            {
                int n = 1;
                string backupPath;
                do
                {
                    backupPath = Path.Combine(modDir, $"fxmm-backup-{n:D3}.zip");
                    n++;
                } while (File.Exists(backupPath));

                var files = Directory.GetFiles(modDir, "*", SearchOption.AllDirectories)
                    .Where(f => !Path.GetFileName(f).Contains("fxmm-backup", StringComparison.OrdinalIgnoreCase))
                    .ToList();
                if (files.Count == 0)
                    return;

                var map = new Dictionary<string, string>();
                foreach (var file in files)
                    map[Path.GetRelativePath(modDir, file)] = file;
                ArchiveHelper.CreateArchiveFromFiles(backupPath, map);
                Logger.LogInfo($"Created queued install backup: {backupPath}");
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to create queued install backup", ex);
            }
        }

        private static void CleanModFolder(string modDir, bool keepPreviews)
        {
            foreach (var dir in Directory.GetDirectories(modDir, "*", SearchOption.AllDirectories)
                         .OrderByDescending(d => d.Length))
            {
                try
                {
                    if (Directory.Exists(dir))
                        Directory.Delete(dir, recursive: true);
                }
                catch (Exception ex)
                {
                    Logger.LogError($"Failed to clean directory {dir}", ex);
                }
            }

            foreach (var file in Directory.GetFiles(modDir))
            {
                var fileName = Path.GetFileName(file);
                if (fileName.Equals("mod.json", StringComparison.OrdinalIgnoreCase) ||
                    fileName.StartsWith("fxmm-backup", StringComparison.OrdinalIgnoreCase) ||
                    (keepPreviews && IsPreviewOrMinitileImage(file)))
                    continue;

                try
                {
                    File.Delete(file);
                }
                catch (Exception ex)
                {
                    Logger.LogError($"Failed to clean file {file}", ex);
                }
            }
        }

        private static void DeletePreviewFiles(string modDir)
        {
            if (!Directory.Exists(modDir))
                return;

            foreach (var file in Directory.GetFiles(modDir).Where(IsPreviewOrMinitileImage).ToList())
            {
                try
                {
                    File.Delete(file);
                }
                catch (Exception ex)
                {
                    Logger.LogWarning($"Failed to delete old preview {file}: {ex.Message}");
                }
            }
        }

        private static async Task CreateOrUpdateModJsonAsync(GameBananaInstallRequest request, string modDir, string categoryFolder)
        {
            string gbChangeDate = "0000-00-00";
            if (request.DateUpdatedTimestamp > 0)
            {
                try
                {
                    gbChangeDate = DateTimeOffset.FromUnixTimeSeconds(request.DateUpdatedTimestamp).DateTime.ToString("yyyy-MM-dd");
                }
                catch
                {
                }
            }

            var modJson = new
            {
                author = request.AuthorName,
                url = request.ProfileUrl ?? "https://",
                version = string.IsNullOrWhiteSpace(request.Version) ? " " : request.Version,
                dateChecked = DateTime.Now.ToString("yyyy-MM-dd"),
                dateUpdated = DateTime.Now.ToString("yyyy-MM-dd"),
                gbChangeDate,
                isNSFW = request.IsNSFW,
                hotkeys = Array.Empty<object>()
            };

            await FileAccessQueue.WriteAllTextAsync(
                content: JsonSerializer.Serialize(modJson, new JsonSerializerOptions { WriteIndented = true }),
                filePath: Path.Combine(modDir, "mod.json"));

            var name = Path.GetFileName(modDir);
            if (name.StartsWith("DISABLED_", StringComparison.OrdinalIgnoreCase))
                name = name.Substring(9);
            ModListManager.RemoveFromOutdatedList(categoryFolder, name);
        }

        private static async Task<string> CommitAsync(string workDir, string targetPath, bool isUpdate, string modsRoot, GameBananaInstallRequest request, QueueOperationContext context)
        {
            if (isUpdate && !Directory.Exists(targetPath))
            {
                var categoryDir = Path.Combine(modsRoot, request.CategoryFolder);
                targetPath = NewInstallDirectory(categoryDir, request.FolderName);
                isUpdate = false;
            }

            var finalCategoryDir = Path.GetDirectoryName(targetPath)
                ?? throw new InvalidOperationException(QueueT("Queue_Error_InvalidCategory"));
            Directory.CreateDirectory(finalCategoryDir);
            var stagingPath = Path.Combine(finalCategoryDir, ".fxmm-stage-" + Guid.NewGuid().ToString("N"));
            var rollbackPath = Path.Combine(finalCategoryDir, ".fxmm-rollback-" + Guid.NewGuid().ToString("N"));

            try
            {
                await Task.Run(
                    () => FileTreeHelper.CopyDirectory(workDir, stagingPath, context.CancellationToken),
                    context.CancellationToken);

                bool movedOld = false;
                try
                {
                    if (isUpdate && Directory.Exists(targetPath))
                    {
                        Directory.Move(targetPath, rollbackPath);
                        movedOld = true;
                    }
                    Directory.Move(stagingPath, targetPath);
                }
                catch
                {
                    if (movedOld && Directory.Exists(rollbackPath) && !Directory.Exists(targetPath))
                    {
                        try
                        {
                            Directory.Move(rollbackPath, targetPath);
                        }
                        catch (Exception ex)
                        {
                            Logger.LogError("Failed to roll back queued mod install", ex);
                        }
                    }
                    throw;
                }

                if (movedOld && Directory.Exists(rollbackPath))
                {
                    try
                    {
                        Directory.Delete(rollbackPath, recursive: true);
                    }
                    catch (Exception ex)
                    {
                        Logger.LogWarning($"Failed to clean rollback folder: {ex.Message}");
                    }
                }

                return targetPath;
            }
            finally
            {
                try
                {
                    if (Directory.Exists(stagingPath))
                        Directory.Delete(stagingPath, recursive: true);
                }
                catch (Exception ex)
                {
                    Logger.LogWarning($"Failed to clean staging folder: {ex.Message}");
                }

                if (!isUpdate && Directory.Exists(rollbackPath))
                {
                    try { Directory.Delete(rollbackPath, recursive: true); } catch { }
                }
            }
        }
    }
}
