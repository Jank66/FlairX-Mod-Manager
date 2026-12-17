using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

// Hide console window
if (OperatingSystem.IsWindows())
{
    var handle = GetConsoleWindow();
    if (handle != IntPtr.Zero)
    {
        ShowWindow(handle, 0); // SW_HIDE = 0
    }
}

if (Array.IndexOf(args, "--apply-update") >= 0)
{
    return Updater.Run(args);
}

string? logPath = null;

try
{
    // Get launcher directory (use ProcessPath for single-file exe)
    var launcherExePath = Environment.ProcessPath ?? Process.GetCurrentProcess().MainModule?.FileName;
    if (string.IsNullOrEmpty(launcherExePath))
    {
        Log(logPath, "ERROR: Could not determine launcher exe path");
        return 1;
    }

    var launcherDir = Path.GetDirectoryName(launcherExePath);
    if (string.IsNullOrEmpty(launcherDir))
    {
        Log(logPath, "ERROR: Could not determine launcher directory");
        return 1;
    }

    // Setup log file path
    var settingsDir = Path.Combine(launcherDir, "app", "Settings");
    Directory.CreateDirectory(settingsDir);
    logPath = Path.Combine(settingsDir, "launcher.log");

    Log(logPath, "=== Launcher started ===");
    Log(logPath, $"Launcher path: {launcherExePath}");
    Log(logPath, $"Launcher directory: {launcherDir}");
    Log(logPath, $"OS: {Environment.OSVersion}");
    Log(logPath, $".NET version: {Environment.Version}");

    var exePath = Path.Combine(launcherDir, "app", "FlairX Mod Manager.exe");
    Log(logPath, $"Target exe path: {exePath}");

    // Check if main exe exists
    if (!File.Exists(exePath))
    {
        Log(logPath, "ERROR: Main exe not found!");
        return 1;
    }

    Log(logPath, "Main exe found");

    var workingDir = Path.GetDirectoryName(exePath);
    if (string.IsNullOrEmpty(workingDir))
    {
        Log(logPath, "ERROR: Could not determine working directory");
        return 1;
    }

    Log(logPath, $"Working directory: {workingDir}");

    // Launch main application
    var startInfo = new ProcessStartInfo
    {
        FileName = exePath,
        UseShellExecute = true,
        WorkingDirectory = workingDir,
        CreateNoWindow = true
    };

    Log(logPath, "Starting main application...");
    var process = Process.Start(startInfo);

    // Wait a moment to ensure main app started successfully
    if (process != null)
    {
        Log(logPath, $"Process started with PID: {process.Id}");
        Thread.Sleep(500);

        // Check if main process is still running
        if (!process.HasExited)
        {
            Log(logPath, "Main app is running, launcher exiting successfully");
            return 0;
        }

        Log(logPath, $"ERROR: Main app exited immediately with code: {process.ExitCode}");
    }
    else
    {
        Log(logPath, "ERROR: Process.Start returned null");
    }
}
catch (Exception ex)
{
    Log(logPath, $"EXCEPTION: {ex.GetType().Name}: {ex.Message}");
    Log(logPath, $"Stack trace: {ex.StackTrace}");
}

return 1;

// Logging function with anonymization
static void Log(string? logPath, string message)
{
    try
    {
        var timestamp = DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss.fff");
        var anonymizedMessage = PathPrivacy.Anonymize(message);
        var logLine = $"[{timestamp}] {anonymizedMessage}";

        if (!string.IsNullOrEmpty(logPath))
        {
            File.AppendAllText(logPath, logLine + Environment.NewLine);
        }
    }
    catch
    {
        // Silent fail for logging
    }
}

// Win32 API imports
[DllImport("kernel32.dll")]
static extern IntPtr GetConsoleWindow();

[DllImport("user32.dll")]
static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

/// <summary>
/// Removes user-specific parts of paths from log messages.
/// </summary>
internal static class PathPrivacy
{
    public static string Anonymize(string message)
    {
        if (string.IsNullOrEmpty(message))
            return message;

        var anonymized = message;

        // Replace user profile path
        var userProfile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!string.IsNullOrEmpty(userProfile))
        {
            anonymized = anonymized.Replace(userProfile, "<USER_PROFILE>", StringComparison.OrdinalIgnoreCase);
        }

        // Replace username
        var userName = Environment.UserName;
        if (!string.IsNullOrEmpty(userName))
        {
            anonymized = anonymized.Replace(userName, "<USER>", StringComparison.OrdinalIgnoreCase);
        }

        // Replace machine name
        var machineName = Environment.MachineName;
        if (!string.IsNullOrEmpty(machineName))
        {
            anonymized = anonymized.Replace(machineName, "<MACHINE>", StringComparison.OrdinalIgnoreCase);
        }

        // Replace common C:\Users\<name> patterns
        anonymized = System.Text.RegularExpressions.Regex.Replace(
            anonymized,
            @"C:\\Users\\[^\\]+",
            "C:\\Users\\<USER>",
            System.Text.RegularExpressions.RegexOptions.IgnoreCase
        );

        // Replace common user directories
        anonymized = anonymized
            .Replace("\\AppData\\", "\\<APPDATA>\\", StringComparison.OrdinalIgnoreCase)
            .Replace("\\Documents\\", "\\<DOCUMENTS>\\", StringComparison.OrdinalIgnoreCase)
            .Replace("\\Desktop\\", "\\<DESKTOP>\\", StringComparison.OrdinalIgnoreCase)
            .Replace("\\Downloads\\", "\\<DOWNLOADS>\\", StringComparison.OrdinalIgnoreCase);

        return anonymized;
    }
}

/// <summary>
/// Applies an already downloaded, verified and extracted update package.
/// </summary>
/// <remarks>
/// The main application copies the launcher from the new package to a temporary folder
/// outside the install directory and starts it with:
/// <c>--apply-update --source &lt;extracted&gt; --target &lt;install root&gt; --wait-pid &lt;pid&gt; [--clear-settings]</c>.
/// Running from that copy outside the install directory means every installed file, the
/// launcher included, can be replaced - the job update.bat used to do. Unlike update.bat it
/// does not break on paths with non-ASCII characters or '%', and "clear settings" cannot
/// delete the update files halfway through.
/// </remarks>
internal static class Updater
{
    private const string AppExeName = "FlairX Mod Manager.exe";
    private const string AppProcessName = "FlairX Mod Manager";
    private const string LauncherExeName = "FlairX Mod Manager Launcher.exe";

    private static readonly List<string> _logLines = new();
    private static string? _logPath;

    public static int Run(string[] args)
    {
        string? source = GetArg(args, "--source");
        string? target = GetArg(args, "--target");
        bool clearSettings = Array.IndexOf(args, "--clear-settings") >= 0;
        int.TryParse(GetArg(args, "--wait-pid"), out var waitPid);

        if (!string.IsNullOrEmpty(source))
        {
            var updateRoot = Path.GetDirectoryName(Path.GetFullPath(source));
            if (!string.IsNullOrEmpty(updateRoot))
            {
                _logPath = Path.Combine(updateRoot, "updater.log");
            }
        }

        Log("=== Updater started ===");
        Log($"Source: {source}");
        Log($"Target: {target}");
        Log($"Wait PID: {waitPid}, clear settings: {clearSettings}");

        if (string.IsNullOrEmpty(source) || string.IsNullOrEmpty(target) ||
            !Directory.Exists(source) || !Directory.Exists(target))
        {
            Log("ERROR: Missing or invalid --source/--target");
            ShowError("The update could not be applied because its files are missing.");
            return 1;
        }

        source = Path.GetFullPath(source);
        target = Path.GetFullPath(target);

        bool success = false;
        try
        {
            WaitForApplicationExit(waitPid, target);

            if (clearSettings)
            {
                var settingsDir = Path.Combine(target, "app", "Settings");
                if (Directory.Exists(settingsDir))
                {
                    Log("Clearing settings folder");
                    Retry(() => Directory.Delete(settingsDir, true), "delete settings folder");
                }
            }

            Log("Copying files...");
            var copied = CopyTree(source, target);
            Log($"Copied {copied} files");

            if (!File.Exists(Path.Combine(target, "app", AppExeName)))
            {
                throw new FileNotFoundException("Main executable not found after the update.");
            }

            success = true;
            Log("Update completed successfully");
        }
        catch (Exception ex)
        {
            Log($"ERROR: {ex.GetType().Name}: {ex.Message}");
            Log($"Stack trace: {ex.StackTrace}");
            ShowError(
                "The update could not be completed:\n\n" + ex.Message +
                "\n\nIf FlairX Mod Manager does not start, download the latest release again and extract it over the existing folder.");
        }
        finally
        {
            PersistLogToSettings(target);
        }

        StartApplication(target);
        return success ? 0 : 1;
    }

    private static string? GetArg(string[] args, string name)
    {
        var index = Array.IndexOf(args, name);
        return index >= 0 && index + 1 < args.Length ? args[index + 1] : null;
    }

    private static void WaitForApplicationExit(int pid, string target)
    {
        if (pid > 0)
        {
            try
            {
                using var process = Process.GetProcessById(pid);
                // Never wait on (or kill) an unrelated process that reused the PID.
                if (string.Equals(process.ProcessName, AppProcessName, StringComparison.OrdinalIgnoreCase))
                {
                    Log($"Waiting for PID {pid} to exit...");
                    if (!process.WaitForExit(60_000))
                    {
                        Log("Application did not exit within 60 s, terminating it");
                        process.Kill(entireProcessTree: true);
                        process.WaitForExit(10_000);
                    }
                }
            }
            catch (ArgumentException)
            {
                // Already exited.
            }
            catch (Exception ex)
            {
                Log($"WARN: Waiting for PID {pid} failed: {ex.Message}");
            }
        }

        // Any other instance started from the same install folder still locks its files.
        var appDir = Path.Combine(target, "app") + Path.DirectorySeparatorChar;
        foreach (var process in Process.GetProcessesByName(AppProcessName))
        {
            using (process)
            {
                try
                {
                    var path = process.MainModule?.FileName;
                    if (path != null && path.StartsWith(appDir, StringComparison.OrdinalIgnoreCase))
                    {
                        Log($"Terminating leftover instance (PID {process.Id})");
                        process.Kill(entireProcessTree: true);
                        process.WaitForExit(10_000);
                    }
                }
                catch (Exception ex)
                {
                    Log($"WARN: Could not inspect process {process.Id}: {ex.Message}");
                }
            }
        }

        // Give the OS a moment to release file handles.
        Thread.Sleep(500);
    }

    private static int CopyTree(string sourceDir, string targetDir)
    {
        var count = 0;
        Directory.CreateDirectory(targetDir);

        foreach (var file in Directory.GetFiles(sourceDir))
        {
            var name = Path.GetFileName(file);
            if (name.EndsWith(".log", StringComparison.OrdinalIgnoreCase) ||
                name.EndsWith(".tmp", StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }

            var destination = Path.Combine(targetDir, name);
            Retry(() =>
            {
                if (File.Exists(destination))
                {
                    var attributes = File.GetAttributes(destination);
                    if ((attributes & FileAttributes.ReadOnly) != 0)
                    {
                        File.SetAttributes(destination, attributes & ~FileAttributes.ReadOnly);
                    }
                }
                File.Copy(file, destination, overwrite: true);
            }, $"copy {name}");
            count++;
        }

        foreach (var dir in Directory.GetDirectories(sourceDir))
        {
            var name = Path.GetFileName(dir);
            if (name.Equals(".git", StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }

            count += CopyTree(dir, Path.Combine(targetDir, name));
        }

        return count;
    }

    private static void Retry(Action action, string description)
    {
        const int attempts = 10;
        for (int attempt = 1; ; attempt++)
        {
            try
            {
                action();
                return;
            }
            catch (Exception ex) when ((ex is IOException || ex is UnauthorizedAccessException) && attempt < attempts)
            {
                Log($"Retry {attempt}/{attempts} ({description}): {ex.Message}");
                Thread.Sleep(500 * attempt);
            }
        }
    }

    private static void StartApplication(string target)
    {
        try
        {
            var launcher = Path.Combine(target, LauncherExeName);
            var appExe = Path.Combine(target, "app", AppExeName);
            var exe = File.Exists(launcher) ? launcher : appExe;
            if (!File.Exists(exe))
            {
                Log("ERROR: Nothing to start");
                return;
            }

            Log($"Starting {Path.GetFileName(exe)}");
            Process.Start(new ProcessStartInfo
            {
                FileName = exe,
                UseShellExecute = true,
                WorkingDirectory = Path.GetDirectoryName(exe)!
            })?.Dispose();
        }
        catch (Exception ex)
        {
            Log($"ERROR: Could not start the application: {ex.Message}");
        }
    }

    private static void PersistLogToSettings(string? target)
    {
        if (string.IsNullOrEmpty(target))
            return;

        try
        {
            var settingsDir = Path.Combine(target, "app", "Settings");
            Directory.CreateDirectory(settingsDir);
            File.WriteAllLines(Path.Combine(settingsDir, "updater.log"), _logLines);
        }
        catch
        {
            // The log next to the update files is still available.
        }
    }

    private static void Log(string message)
    {
        var line = $"[{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}] {PathPrivacy.Anonymize(message)}";
        _logLines.Add(line);

        if (string.IsNullOrEmpty(_logPath))
            return;

        try
        {
            File.AppendAllText(_logPath, line + Environment.NewLine);
        }
        catch
        {
            // Logging must never break the update.
        }
    }

    private static void ShowError(string message)
    {
        try
        {
            MessageBoxW(IntPtr.Zero, message, "FlairX Mod Manager Update", 0x10 /* MB_ICONERROR */);
        }
        catch
        {
            // No UI available.
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBoxW(IntPtr hWnd, string text, string caption, uint type);
}
