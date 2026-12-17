using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;

namespace FlairX_Mod_Manager
{
    /// <summary>
    /// Shutdown, restart and single-instance activation.
    /// </summary>
    public sealed partial class MainWindow
    {
        private bool _shutdownCleanupDone;

        // SetForegroundWindow P/Invoke is declared in MainWindow.Tray.cs

        /// <summary>
        /// Shows the window (also from the tray) and brings it to the foreground.
        /// Called when a second instance of the app is started.
        /// </summary>
        public void BringToFront()
        {
            try
            {
                ShowFromTray();
                SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(this));
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to bring the window to the front", ex);
            }
        }

        /// <summary>
        /// Saves state, releases global resources and exits. Used by tray exit, restart and the updater,
        /// so neither has to kill the process while it may still be writing files.
        /// </summary>
        public void ShutdownGracefully()
        {
            Logger.LogInfo("Shutting down gracefully");
            _isClosingToTray = false;
            PerformShutdownCleanup();
            ScheduleForcedProcessExit();
            Application.Current.Exit();
        }

        /// <summary>
        /// Cleanup shared by the Closed handler and <see cref="ShutdownGracefully"/>. Runs once.
        /// </summary>
        private void PerformShutdownCleanup()
        {
            if (_shutdownCleanupDone)
                return;
            _shutdownCleanupDone = true;

            try
            {
                SaveWindowState();
                _globalHotkeyManager?.Dispose();

                // Do not leave background downloads/installs running after the window is closed.
                Services.OperationQueue.Shutdown();

                // Stop global gamepad
                StopGlobalGamepad();

                // Close overlay window
                CloseOverlayWindow();

                // Clean up tray icon
                if (_trayIconCreated)
                {
                    Shell_NotifyIcon(NIM_DELETE, ref _notifyIconData);
                    _trayIconCreated = false;
                }

                // Dispose icon
                _trayIcon?.Dispose();
                _trayIcon = null;
            }
            catch (Exception ex)
            {
                Logger.LogError("Error during shutdown cleanup", ex);
            }

            Logger.LogInfo("MainWindow: shutdown cleanup done");
            Logger.Flush();
        }

        /// <summary>
        /// Safety net for lingering windows: ends the process if a normal exit has not
        /// happened after the delay. Cleanup has already run and the log is flushed.
        /// </summary>
        private static void ScheduleForcedProcessExit(int delayMs = 2000)
        {
            Task.Run(async () =>
            {
                await Task.Delay(delayMs);
                try
                {
                    Logger.LogInfo("MainWindow: forcing process exit");
                    Logger.Flush();
                    Process.GetCurrentProcess().Kill();
                }
                catch
                {
                    // Process already exited
                }
            });
        }

        /// <summary>
        /// Starts a new instance that waits for this one to exit, then shuts this one down cleanly.
        /// </summary>
        internal void RestartApplication()
        {
            try
            {
                var exePath = Environment.ProcessPath;
                if (string.IsNullOrEmpty(exePath) || !File.Exists(exePath))
                {
                    exePath = Path.Combine(AppContext.BaseDirectory, "FlairX Mod Manager.exe");
                }

                Logger.LogInfo($"Restart: executable path = {exePath}");

                if (!File.Exists(exePath))
                {
                    Logger.LogError($"Restart: could not find executable at path: {exePath}");
                    var lang = SharedUtilities.LoadLanguageDictionary();
                    ShowErrorInfo(SharedUtilities.GetTranslation(lang, "Notify_RestartExeMissing"), 3000);
                    return;
                }

                // ArgumentList quotes correctly, so paths with spaces, apostrophes or '%' are fine.
                var startInfo = new ProcessStartInfo
                {
                    FileName = exePath,
                    UseShellExecute = false,
                    WorkingDirectory = Path.GetDirectoryName(exePath) ?? AppContext.BaseDirectory
                };
                startInfo.ArgumentList.Add("--wait-pid");
                startInfo.ArgumentList.Add(Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture));

                using (Process.Start(startInfo))
                {
                }

                Logger.LogInfo("Restart: new instance started, shutting down");
                ShutdownGracefully();
            }
            catch (Exception ex)
            {
                Logger.LogError("Error restarting application", ex);
                var lang = SharedUtilities.LoadLanguageDictionary();
                ShowErrorInfo(SharedUtilities.GetTranslation(lang, "Notify_RestartExeMissing"), 3000);
            }
        }
    }
}
