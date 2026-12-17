using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;
using Microsoft.UI.Xaml;

namespace FlairX_Mod_Manager
{
    public sealed partial class MainWindow
    {
        /// <summary>Starts the installed XXMI Launcher using the same options as the launcher button.</summary>
        public bool TryLaunchXXMILauncher()
        {
            try
            {
                var exePath = GetXXMILauncherPath();
                if (!File.Exists(exePath))
                {
                    Logger.LogWarning($"XXMI Launcher not found at: {exePath}");
                    return false;
                }

                var psi = new ProcessStartInfo
                {
                    FileName = exePath,
                    UseShellExecute = true,
                    WorkingDirectory = Path.GetDirectoryName(exePath) ?? PathManager.GetAbsolutePath(".")
                };

                if (SettingsManager.Current.SkipXXMILauncherEnabled)
                {
                    var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
                    if (!string.IsNullOrEmpty(gameTag))
                        psi.Arguments = $"--nogui --xxmi {gameTag}";
                }

                using var process = Process.Start(psi);
                Logger.LogInfo($"Launched XXMI Launcher: {exePath} {psi.Arguments}");
                return process != null;
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to launch XXMI Launcher", ex);
                return false;
            }
        }

        private void EnqueueXXMIDownloadInstall()
        {
            var lang = _lang.Count > 0 ? _lang : SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "Download_XXMI") ?? "Download XXMI";
            var starting = SharedUtilities.GetTranslation(lang, "XXMI_Download_Starting") ?? "Starting download...";
            var success = SharedUtilities.GetTranslation(lang, "XXMI_Download_Success") ?? "XXMI Launcher installed successfully!";
            var failed = SharedUtilities.GetTranslation(lang, "XXMI_Download_Failed") ?? "Failed to download XXMI Launcher";

            OperationQueue.Enqueue(title, starting, async context =>
            {
                context.Report(starting, indeterminate: true);
                var progress = new Progress<(int percent, string status)>(p =>
                {
                    if (p.percent > 0)
                        context.Report(p.status, p.percent, indeterminate: false);
                    else
                        context.Report(p.status, indeterminate: true);
                });

                var ok = await XXMIDownloader.DownloadAndInstallAsync(
                    progress,
                    lang,
                    context.CancellationToken,
                    canCancel => context.SetCanCancel(canCancel));

                context.ThrowIfCancellationRequested();
                if (!ok)
                    throw new InvalidOperationException(failed);

                context.Report(success, 100, indeterminate: false);
                ShowSuccessInfo(success, 3000);
                TryLaunchXXMILauncher();
            }, dedupeKey: "xxmi-install");
        }
    }
}
