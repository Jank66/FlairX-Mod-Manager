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

        public static async Task<bool> DownloadAndInstallUpdateAsync(string downloadUrl, IProgress<int>? progress = null, bool clearSettings = false, string? expectedSha256 = null)
        {
            try
            {
                var tempDir = PathManager.GetTempDirectory("Update");
                var archivePath = Path.Combine(tempDir, "update.zip");
                
                // Create temp directory
                if (Directory.Exists(tempDir))
                    Directory.Delete(tempDir, true);
                Directory.CreateDirectory(tempDir);
                
                // Download update
                Logger.LogInfo($"Downloading update from: {downloadUrl}");
                using (var response = await _httpClient.GetAsync(downloadUrl, HttpCompletionOption.ResponseHeadersRead))
                {
                    response.EnsureSuccessStatusCode();
                    
                    var totalBytes = response.Content.Headers.ContentLength ?? 0;
                    var downloadedBytes = 0L;
                    
                    using var contentStream = await response.Content.ReadAsStreamAsync();
                    using var fileStream = new FileStream(archivePath, FileMode.Create, FileAccess.Write, FileShare.None, 8192, true);
                    
                    var buffer = new byte[8192];
                    int bytesRead;
                    
                    while ((bytesRead = await contentStream.ReadAsync(buffer, 0, buffer.Length)) > 0)
                    {
                        await fileStream.WriteAsync(buffer, 0, bytesRead);
                        downloadedBytes += bytesRead;
                        
                        if (totalBytes > 0)
                        {
                            var progressPercentage = (int)((downloadedBytes * 100) / totalBytes);
                            progress?.Report(progressPercentage);
                        }
                    }
                }
                
                Logger.LogInfo("Download completed, extracting update...");

                if (!string.IsNullOrWhiteSpace(expectedSha256))
                {
                    var actualSha256 = await ComputeSha256Async(archivePath);
                    if (!actualSha256.Equals(expectedSha256.Trim(), StringComparison.OrdinalIgnoreCase))
                    {
                        throw new InvalidDataException(
                            $"Update archive SHA-256 mismatch. Expected {expectedSha256}, got {actualSha256}.");
                    }

                    Logger.LogInfo("Update archive SHA-256 verified");
                }
                else
                {
                    Logger.LogWarning("Update archive has no SHA-256 checksum; verification was skipped");
                }
                
                // Extract to temp directory using SharpSevenZip
                var extractPath = Path.Combine(tempDir, "extracted");
                Directory.CreateDirectory(extractPath);
                
                try
                {
                    Logger.LogInfo($"Extracting archive: {archivePath}");
                    ArchiveHelper.ExtractToDirectory(archivePath, extractPath);
                    
                    // Check if all files are in a single root folder and skip it
                    var topLevelItems = Directory.GetFileSystemEntries(extractPath);
                    if (topLevelItems.Length == 1 && Directory.Exists(topLevelItems[0]))
                    {
                        var rootFolder = topLevelItems[0];
                        Logger.LogInfo($"Skipping root folder: {Path.GetFileName(rootFolder)}");
                        
                        // Move all files from root folder to extract path
                        var tempMoveDir = Path.Combine(tempDir, "temp_move");
                        Directory.Move(rootFolder, tempMoveDir);
                        Directory.Delete(extractPath);
                        Directory.Move(tempMoveDir, extractPath);
                    }
                    
                    Logger.LogInfo($"Extraction completed");
                }
                catch (Exception ex)
                {
                    Logger.LogError("Archive extraction failed", ex);
                    throw;
                }
                
                // Create update script
                var currentExePath = Process.GetCurrentProcess().MainModule?.FileName;
                if (string.IsNullOrEmpty(currentExePath))
                {
                    Logger.LogError("Failed to get current executable path");
                    return false;
                }
                
                var currentDir = Path.GetDirectoryName(currentExePath);
                if (string.IsNullOrEmpty(currentDir))
                {
                    Logger.LogError("Failed to get current directory");
                    return false;
                }
                
                // Go up one directory (from app/ to root with launcher)
                var parentDir = Path.GetDirectoryName(currentDir);
                if (string.IsNullOrEmpty(parentDir))
                {
                    Logger.LogError("Failed to get parent directory");
                    return false;
                }
                
                Logger.LogInfo($"Current exe: {currentExePath}");
                Logger.LogInfo($"Current dir: {currentDir}");
                Logger.LogInfo($"Parent dir (target): {parentDir}");
                
                // Create batch script to replace files after app closes
                var scriptPath = Path.Combine(tempDir, "update.bat");
                
                var script = $@"@echo off
cd /d ""{parentDir}""
timeout /t 3 /nobreak > nul
echo Applying update...

REM Kill any remaining processes
taskkill /f /im ""FlairX Mod Manager.exe"" 2>nul
taskkill /f /im ""FlairX Mod Manager Launcher.exe"" 2>nul
timeout /t 1 /nobreak > nul
{(clearSettings ? $@"
REM Clear settings folder
echo Clearing settings folder...
if exist "".\app\Settings"" rmdir /s /q "".\app\Settings""
" : "")}
REM Try robocopy first (more reliable)
echo Trying robocopy...
robocopy ""{extractPath}"" . /E /IS /IT /R:3 /W:1 /XD .git /XF *.log *.tmp >nul 2>&1
if %errorlevel% lss 8 (
    echo Robocopy completed successfully
    goto :verify
)

REM Fallback to xcopy if robocopy failed or not available
echo Robocopy failed or not available, using xcopy fallback...
xcopy ""{extractPath}\*"" . /E /I /Y /H /R
if %errorlevel% neq 0 (
    echo Both robocopy and xcopy failed!
    pause
    exit /b 1
)
echo Xcopy completed successfully

:verify
REM Verify main executable exists
if not exist "".\app\FlairX Mod Manager.exe"" (
    echo ERROR: Main executable not found after update!
    pause
    exit /b 1
)

echo Update completed successfully!
timeout /t 2 /nobreak > nul
start """" "".\FlairX Mod Manager Launcher.exe""
cd /d ""{Path.GetDirectoryName(tempDir)}""
rmdir /s /q ""{tempDir}""
";
                
                File.WriteAllText(scriptPath, script);
                
                // Start update script and close application
                Logger.LogInfo("Starting update script...");
                Process.Start(new ProcessStartInfo
                {
                    FileName = scriptPath,
                    UseShellExecute = true,
                    CreateNoWindow = true,
                    WindowStyle = ProcessWindowStyle.Hidden
                });
                
                // Close application
                Environment.Exit(0);
                
                return true;
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to download and install update", ex);
                return false;
            }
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
