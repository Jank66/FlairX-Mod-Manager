using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace FlairX_Mod_Manager
{
    public class UpdateChecker
    {
        // GitLab is the active update source. GitHub is disabled while the
        // Jank8 GitHub account is suspended; the old implementation is kept
        // under GITHUB_UPDATER_ENABLED at the bottom of this file.
        private const string GITLAB_PROJECT = "Jank8%2Fflairx-mod-manager";
        private const string GITLAB_RELEASES_URL =
            "https://gitlab.com/api/v4/projects/" + GITLAB_PROJECT + "/releases?per_page=1";
        
        private static readonly HttpClient _httpClient = CreateHttpClient();

        private static HttpClient CreateHttpClient()
        {
            var handler = new HttpClientHandler
            {
                AllowAutoRedirect = true,
                AutomaticDecompression = System.Net.DecompressionMethods.GZip | System.Net.DecompressionMethods.Deflate
            };
            
            var client = new HttpClient(handler)
            {
                Timeout = TimeSpan.FromMinutes(2)
            };
            
            client.DefaultRequestHeaders.Add("User-Agent", $"Mozilla/5.0 (Windows NT 10.0; Win64; x64) FlairX-Mod-Manager/{AppConstants.APP_VERSION}");
            client.DefaultRequestHeaders.Add("Accept", "application/json");
            
            return client;
        }

        private sealed record ReleaseAsset(string Name, string Url);

        public static async Task<(bool updateAvailable, string latestVersion, string downloadUrl, string changelog, string? sha256)?> CheckForUpdatesAsync()
        {
#if GITHUB_UPDATER_ENABLED
            return await CheckForUpdatesFromGitHubAsync();
#else
            Logger.LogInfo("=== UPDATE CHECK STARTED (GitLab) ===");
            try
            {
                Logger.LogInfo($"Checking for updates at: {GITLAB_RELEASES_URL}");

                var response = await _httpClient.GetStringAsync(GITLAB_RELEASES_URL);
                using var doc = JsonDocument.Parse(response);
                var root = doc.RootElement;

                if (root.ValueKind != JsonValueKind.Array || root.GetArrayLength() == 0)
                {
                    Logger.LogWarning("GitLab returned no releases");
                    return null;
                }

                var release = root[0];
                string? versionSource = release.TryGetProperty("tag_name", out var tagElement)
                    ? tagElement.GetString()
                    : null;
                Logger.LogInfo($"Latest release tag: {versionSource}");

                if (string.IsNullOrEmpty(versionSource))
                {
                    Logger.LogWarning("Release tag is empty");
                    return null;
                }

                var latestVersion = ExtractVersionFromTag(versionSource);
                if (string.IsNullOrEmpty(latestVersion))
                {
                    Logger.LogWarning($"Could not extract version from: {versionSource}");
                    return null;
                }
                Logger.LogInfo($"Extracted version: {latestVersion}");

                string changelog = "";
                if (release.TryGetProperty("description", out var descriptionElement))
                {
                    changelog = descriptionElement.GetString() ?? "";
                    Logger.LogInfo($"Changelog length: {changelog.Length} characters");
                }

                var assets = new List<ReleaseAsset>();
                if (release.TryGetProperty("assets", out var assetsElement) &&
                    assetsElement.TryGetProperty("links", out var linksElement) &&
                    linksElement.ValueKind == JsonValueKind.Array)
                {
                    foreach (var link in linksElement.EnumerateArray())
                    {
                        var name = link.TryGetProperty("name", out var nameElement)
                            ? nameElement.GetString() ?? ""
                            : "";
                        var url = link.TryGetProperty("direct_asset_url", out var directElement)
                            ? directElement.GetString()
                            : null;
                        if (string.IsNullOrWhiteSpace(url) &&
                            link.TryGetProperty("url", out var urlElement))
                        {
                            url = urlElement.GetString();
                        }

                        if (string.IsNullOrWhiteSpace(name) || string.IsNullOrWhiteSpace(url))
                        {
                            continue;
                        }

                        if (Uri.TryCreate(url, UriKind.Relative, out _))
                        {
                            url = new Uri(new Uri("https://gitlab.com"), url).ToString();
                        }

                        Logger.LogInfo($"Release asset: {name} -> {url}");
                        assets.Add(new ReleaseAsset(name, url));
                    }
                }

                if (assets.Count == 0)
                {
                    Logger.LogWarning("No release asset links found");
                    return null;
                }

                var zipAsset = assets.FirstOrDefault(IsUpdateZipAsset);
                if (zipAsset == null)
                {
                    Logger.LogWarning("No .zip download asset found");
                    return null;
                }

                var shaAsset = assets.FirstOrDefault(a =>
                    a.Name.Contains("sha256", StringComparison.OrdinalIgnoreCase) ||
                    a.Url.Contains(".sha256", StringComparison.OrdinalIgnoreCase) ||
                    a.Name.Contains("checksum", StringComparison.OrdinalIgnoreCase));

                var sha256 = shaAsset != null
                    ? ExtractSha256ForFile(await _httpClient.GetStringAsync(shaAsset.Url), zipAsset.Name)
                    : ExtractSha256(changelog);

                if (string.IsNullOrEmpty(sha256))
                {
                    Logger.LogError("No SHA-256 checksum found for the update ZIP; refusing the update. " +
                                    "Publish a .sha256 sidecar asset or put the hash in the release description.");
                    return null;
                }

                Logger.LogInfo($"Update SHA-256: {sha256[..12]}...");

                var updateAvailable = IsNewerVersion(AppConstants.APP_VERSION, latestVersion);
                Logger.LogInfo($"Current version: {AppConstants.APP_VERSION}, Latest version: {latestVersion}, Update available: {updateAvailable}");

                return (updateAvailable, latestVersion, zipAsset.Url, changelog, sha256);
            }
            catch (HttpRequestException ex)
            {
                var innerMessage = ex.InnerException?.Message ?? "No inner exception";
                Logger.LogError($"HTTP error checking for updates: {ex.Message} | Inner: {innerMessage} | StatusCode: {ex.StatusCode}", ex);
                return null;
            }
            catch (TaskCanceledException ex) when (ex.InnerException is TimeoutException)
            {
                Logger.LogError("Timeout while checking for updates (2 min limit exceeded)", ex);
                return null;
            }
            catch (JsonException ex)
            {
                Logger.LogError($"JSON parsing error: {ex.Message}", ex);
                return null;
            }
            catch (Exception ex)
            {
                Logger.LogError($"Unexpected error checking for updates: {ex.Message} | Full: {ex}", ex);
                return null;
            }
#endif
        }

        private static bool IsUpdateZipAsset(ReleaseAsset asset)
        {
            // A checksum asset is often named "Something.zip.sha256" or has a
            // ".zip.sha256" URL. Never treat that as the update archive.
            if (asset.Name.Contains("sha256", StringComparison.OrdinalIgnoreCase) ||
                asset.Name.Contains("checksum", StringComparison.OrdinalIgnoreCase) ||
                asset.Url.Contains(".sha256", StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }

            if (asset.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }

            var path = asset.Url.Split('?')[0].Split('#')[0];
            return path.EndsWith(".zip", StringComparison.OrdinalIgnoreCase);
        }

        private static string? ExtractSha256(string? text)
        {
            if (string.IsNullOrWhiteSpace(text))
            {
                return null;
            }

            var match = Regex.Match(text, @"(?i)\b(?:sha256[:\s]*)?([a-f0-9]{64})\b");
            return match.Success ? match.Groups[1].Value.ToLowerInvariant() : null;
        }

        private static string? ExtractSha256ForFile(string checksums, string fileName)
        {
            foreach (var line in checksums.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries))
            {
                if (line.Contains(fileName, StringComparison.OrdinalIgnoreCase))
                {
                    var hash = ExtractSha256(line);
                    if (!string.IsNullOrEmpty(hash))
                    {
                        return hash;
                    }
                }
            }

            // A checksum file with a single hash and no filename is still valid.
            return ExtractSha256(checksums);
        }

        private static string? ExtractVersionFromTag(string tag)
        {
            try
            {
                // Remove common prefixes
                tag = tag.Trim();
                
                // Remove "Release " prefix if present
                if (tag.StartsWith("Release ", StringComparison.OrdinalIgnoreCase))
                {
                    tag = tag.Substring(8).Trim();
                }
                
                // Remove 'v' prefix if present
                tag = tag.TrimStart('v', 'V');
                
                // Try to parse as version to validate format
                if (Version.TryParse(tag, out _))
                {
                    return tag;
                }
                
                // If parsing failed, try to extract version pattern (X.X.X)
                var match = System.Text.RegularExpressions.Regex.Match(tag, @"(\d+\.\d+\.\d+)");
                if (match.Success)
                {
                    return match.Groups[1].Value;
                }
                
                return null;
            }
            catch
            {
                return null;
            }
        }

        private static bool IsNewerVersion(string currentVersion, string latestVersion)
        {
            try
            {
                var current = Version.Parse(currentVersion);
                var latest = Version.Parse(latestVersion);
                return latest > current;
            }
            catch
            {
                return false;
            }
        }

        private const string UpdateFolderName = ".fxmm-update";
        private const string AppExeName = "FlairX Mod Manager.exe";
        private const string LauncherExeName = "FlairX Mod Manager Launcher.exe";
        private const string UpdaterExeName = "FlairX Mod Manager Updater.exe";

        /// <summary>
        /// Downloads, verifies and extracts the update, then hands it to the updater (the
        /// launcher from the new package, started from a temporary copy) and closes the app.
        /// </summary>
        /// <remarks>
        /// The update files live outside <c>app\Settings</c>, so "clear settings" can no longer
        /// delete them halfway through, and no batch file is involved, so install paths with
        /// non-ASCII characters or '%' work.
        /// </remarks>
        public static async Task<bool> DownloadAndInstallUpdateAsync(string downloadUrl, IProgress<int>? progress = null, bool clearSettings = false, string? expectedSha256 = null)
        {
            try
            {
                if (string.IsNullOrWhiteSpace(expectedSha256))
                {
                    Logger.LogError("Update refused: no SHA-256 checksum was provided for the update archive");
                    return false;
                }

                var currentExePath = Environment.ProcessPath ?? Process.GetCurrentProcess().MainModule?.FileName;
                var currentDir = string.IsNullOrEmpty(currentExePath) ? null : Path.GetDirectoryName(currentExePath);
                // The app lives in <root>\app; the launcher and the update target are in <root>.
                var installRoot = string.IsNullOrEmpty(currentDir) ? null : Path.GetDirectoryName(currentDir);
                if (string.IsNullOrEmpty(installRoot))
                {
                    Logger.LogError("Failed to determine the install directory");
                    return false;
                }

                Logger.LogInfo($"Current exe: {currentExePath}");
                Logger.LogInfo($"Install root (target): {installRoot}");

                var updateRoot = PrepareUpdateRoot(installRoot);
                var archivePath = Path.Combine(updateRoot, "update.zip");
                var extractPath = Path.Combine(updateRoot, "extracted");

                // Download update
                Logger.LogInfo($"Downloading update from: {downloadUrl}");
                using (var response = await _httpClient.GetAsync(downloadUrl, HttpCompletionOption.ResponseHeadersRead))
                {
                    response.EnsureSuccessStatusCode();

                    var totalBytes = response.Content.Headers.ContentLength ?? 0;
                    var downloadedBytes = 0L;

                    await using var contentStream = await response.Content.ReadAsStreamAsync();
                    await using var fileStream = new FileStream(archivePath, FileMode.Create, FileAccess.Write, FileShare.None, 81920, true);

                    var buffer = new byte[81920];
                    int bytesRead;

                    while ((bytesRead = await contentStream.ReadAsync(buffer)) > 0)
                    {
                        await fileStream.WriteAsync(buffer.AsMemory(0, bytesRead));
                        downloadedBytes += bytesRead;

                        if (totalBytes > 0)
                        {
                            progress?.Report((int)(downloadedBytes * 100 / totalBytes));
                        }
                    }
                }

                var actualSha256 = await ComputeSha256Async(archivePath);
                if (!actualSha256.Equals(expectedSha256.Trim(), StringComparison.OrdinalIgnoreCase))
                {
                    throw new InvalidDataException(
                        $"Update archive SHA-256 mismatch. Expected {expectedSha256}, got {actualSha256}.");
                }
                Logger.LogInfo("Update archive SHA-256 verified");

                Directory.CreateDirectory(extractPath);
                Logger.LogInfo("Extracting update archive");
                await Task.Run(() => ArchiveHelper.ExtractToDirectory(archivePath, extractPath));

                // Packages built with a single root folder are unwrapped.
                var topLevelItems = Directory.GetFileSystemEntries(extractPath);
                if (topLevelItems.Length == 1 && Directory.Exists(topLevelItems[0]))
                {
                    Logger.LogInfo($"Skipping root folder: {Path.GetFileName(topLevelItems[0])}");
                    var unwrapped = Path.Combine(updateRoot, "unwrapped");
                    Directory.Move(topLevelItems[0], unwrapped);
                    Directory.Delete(extractPath);
                    Directory.Move(unwrapped, extractPath);
                }

                var newLauncher = Path.Combine(extractPath, LauncherExeName);
                if (!File.Exists(Path.Combine(extractPath, "app", AppExeName)) || !File.Exists(newLauncher))
                {
                    throw new InvalidDataException("The update package does not have the expected layout (launcher + app folder).");
                }

                // Run the updater from a copy outside the install folder so it can replace the launcher too.
                var updaterPath = Path.Combine(updateRoot, UpdaterExeName);
                File.Copy(newLauncher, updaterPath, overwrite: true);

                var startInfo = new ProcessStartInfo
                {
                    FileName = updaterPath,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WorkingDirectory = updateRoot
                };
                startInfo.ArgumentList.Add("--apply-update");
                startInfo.ArgumentList.Add("--source");
                startInfo.ArgumentList.Add(extractPath);
                startInfo.ArgumentList.Add("--target");
                startInfo.ArgumentList.Add(installRoot);
                startInfo.ArgumentList.Add("--wait-pid");
                startInfo.ArgumentList.Add(Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture));
                if (clearSettings)
                {
                    startInfo.ArgumentList.Add("--clear-settings");
                }

                Logger.LogInfo("Starting updater and closing the application");
                using (Process.Start(startInfo))
                {
                }

                RequestApplicationShutdown();
                return true;
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to download and install update", ex);
                return false;
            }
        }

        /// <summary>
        /// Returns an empty working folder for the update. The install root is preferred (it is
        /// writable, and a copy within one volume is fast); local app data is the fallback.
        /// </summary>
        private static string PrepareUpdateRoot(string installRoot)
        {
            Exception? lastError = null;
            foreach (var candidate in GetUpdateRootCandidates(installRoot))
            {
                try
                {
                    if (Directory.Exists(candidate))
                        Directory.Delete(candidate, true);
                    Directory.CreateDirectory(candidate);
                    return candidate;
                }
                catch (Exception ex)
                {
                    lastError = ex;
                    Logger.LogWarning($"Update folder not usable ({candidate}): {ex.Message}");
                }
            }

            throw new IOException("No writable folder for the update files.", lastError);
        }

        private static IEnumerable<string> GetUpdateRootCandidates(string installRoot)
        {
            yield return Path.Combine(installRoot, UpdateFolderName);

            var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (!string.IsNullOrEmpty(localAppData))
                yield return Path.Combine(localAppData, "FlairX-Mod-Manager", "Update");
        }

        /// <summary>
        /// Removes files left by a finished update. Called once at startup; failures are ignored.
        /// </summary>
        public static void CleanupLeftoverUpdateFiles()
        {
            try
            {
                var appDir = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
                var installRoot = Path.GetDirectoryName(appDir);
                var candidates = new List<string>();
                if (!string.IsNullOrEmpty(installRoot))
                    candidates.AddRange(GetUpdateRootCandidates(installRoot));

                // Location used by older versions (update.bat).
                candidates.Add(Path.Combine(AppContext.BaseDirectory, "Settings", "Temp", "Update"));

                foreach (var dir in candidates)
                {
                    try
                    {
                        if (Directory.Exists(dir))
                        {
                            Directory.Delete(dir, true);
                            Logger.LogInfo($"Removed leftover update folder: {PathManager.GetRelativePath(dir)}");
                        }
                    }
                    catch (Exception ex)
                    {
                        Logger.LogDebug($"Could not remove update folder {dir}: {ex.Message}");
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogDebug($"Update cleanup skipped: {ex.Message}");
            }
        }

        private static void RequestApplicationShutdown()
        {
            if (Microsoft.UI.Xaml.Application.Current is App app && app.MainWindow is MainWindow mainWindow)
            {
                if (mainWindow.DispatcherQueue.TryEnqueue(mainWindow.ShutdownGracefully))
                    return;
            }

            Logger.Flush();
            Environment.Exit(0);
        }

        private static async Task<string> ComputeSha256Async(string filePath)
        {
            await using var stream = File.OpenRead(filePath);
            var hash = await SHA256.HashDataAsync(stream);
            return Convert.ToHexString(hash).ToLowerInvariant();
        }

        public static string GetCurrentVersion()
        {
            return AppConstants.APP_VERSION_DISPLAY;
        }

#if GITHUB_UPDATER_ENABLED
        // GitHub updater kept for when the account is restored. Define
        // GITHUB_UPDATER_ENABLED and route CheckForUpdatesAsync here to use it.
        private const string GITHUB_REPO_OWNER = "Jank8";
        private const string GITHUB_REPO_NAME = "FlairX-Mod-Manager";

        private static async Task<(bool updateAvailable, string latestVersion, string downloadUrl, string changelog, string? sha256)?> CheckForUpdatesFromGitHubAsync()
        {
            try
            {
                var url = $"https://api.github.com/repos/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/latest";
                Logger.LogInfo($"Checking for updates at: {url}");

                var response = await _httpClient.GetStringAsync(url);
                using var doc = JsonDocument.Parse(response);
                var root = doc.RootElement;

                var versionSource = root.GetProperty("tag_name").GetString();
                if (string.IsNullOrEmpty(versionSource))
                {
                    return null;
                }

                var latestVersion = ExtractVersionFromTag(versionSource);
                if (string.IsNullOrEmpty(latestVersion))
                {
                    return null;
                }

                var changelog = root.TryGetProperty("body", out var bodyElement)
                    ? bodyElement.GetString() ?? ""
                    : "";

                ReleaseAsset? zipAsset = null;
                ReleaseAsset? checksumAsset = null;
                string? digest = null;

                if (root.TryGetProperty("assets", out var assets))
                {
                    foreach (var asset in assets.EnumerateArray())
                    {
                        var name = asset.GetProperty("name").GetString() ?? "";
                        var assetUrl = asset.GetProperty("browser_download_url").GetString() ?? "";
                        if (string.IsNullOrEmpty(assetUrl))
                        {
                            continue;
                        }

                        if (name.Contains("sha256", StringComparison.OrdinalIgnoreCase) ||
                            name.Contains("checksum", StringComparison.OrdinalIgnoreCase))
                        {
                            checksumAsset = new ReleaseAsset(name, assetUrl);
                        }
                        else if (name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
                        {
                            zipAsset = new ReleaseAsset(name, assetUrl);
                            digest = asset.TryGetProperty("digest", out var digestElement)
                                ? digestElement.GetString()
                                : null;
                        }
                    }
                }

                if (zipAsset == null)
                {
                    Logger.LogWarning("No .zip download asset found");
                    return null;
                }

                var sha256 = ExtractSha256(digest);
                if (string.IsNullOrEmpty(sha256) && checksumAsset != null)
                {
                    sha256 = ExtractSha256(await _httpClient.GetStringAsync(checksumAsset.Url));
                }
                if (string.IsNullOrEmpty(sha256))
                {
                    sha256 = ExtractSha256(changelog);
                }
                if (string.IsNullOrEmpty(sha256))
                {
                    Logger.LogError("No SHA-256 checksum found for the GitHub update ZIP");
                    return null;
                }

                var updateAvailable = IsNewerVersion(AppConstants.APP_VERSION, latestVersion);
                return (updateAvailable, latestVersion, zipAsset.Url, changelog, sha256);
            }
            catch (Exception ex)
            {
                Logger.LogError("GitHub update check failed", ex);
                return null;
            }
        }
#endif
    }
}
