using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Collections.Generic;
using System.Text.Json;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class ModInfoBackupPage
    {
        /// <summary>
        /// Refreshes action button labels and hides the legacy per-row progress UI; progress
        /// and cancellation are now shown by the global operation queue.
        /// </summary>
        private void UpdateButtonStates()
        {
            var lang = SharedUtilities.LoadLanguageDictionary("ModInfoBackup");

            if (CreateBackupsButton != null && CreateBackupsText != null)
            {
                CreateBackupsButton.IsEnabled = true;
                CreateBackupsButton.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                CreateBackupsText.Text = SharedUtilities.GetTranslation(lang, "Create");
            }

            if (RestoreBackup1Button != null && RestoreBackup1Text != null)
            {
                RestoreBackup1Button.IsEnabled = RestoreBackup1Button.Tag != null;
                RestoreBackup1Text.Text = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Restore");
            }
            if (RestoreBackup2Button != null && RestoreBackup2Text != null)
            {
                RestoreBackup2Button.IsEnabled = RestoreBackup2Button.Tag != null;
                RestoreBackup2Text.Text = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Restore");
            }
            if (RestoreBackup3Button != null && RestoreBackup3Text != null)
            {
                RestoreBackup3Button.IsEnabled = RestoreBackup3Button.Tag != null;
                RestoreBackup3Text.Text = SharedUtilities.GetTranslation(lang, "ModInfoBackup_Restore");
            }

            if (DeleteBackup1Button != null) DeleteBackup1Button.IsEnabled = true;
            if (DeleteBackup2Button != null) DeleteBackup2Button.IsEnabled = true;
            if (DeleteBackup3Button != null) DeleteBackup3Button.IsEnabled = true;

            HideLegacyProgress();
        }

        private void HideLegacyProgress()
        {
            CreateBackupsProgressBar.Visibility = Visibility.Collapsed;
            CreateBackupsStatusText.Visibility = Visibility.Collapsed;
            RestoreBackup1ProgressBar.Visibility = Visibility.Collapsed;
            RestoreBackup1StatusText.Visibility = Visibility.Collapsed;
            RestoreBackup2ProgressBar.Visibility = Visibility.Collapsed;
            RestoreBackup2StatusText.Visibility = Visibility.Collapsed;
            RestoreBackup3ProgressBar.Visibility = Visibility.Collapsed;
            RestoreBackup3StatusText.Visibility = Visibility.Collapsed;
        }
        private async void RestoreBackupButton_Click(object sender, RoutedEventArgs e)
        {
            try
            {
                if (sender is not Button btn || btn.Tag is not string tag ||
                    !int.TryParse(tag, out int backupNum) || backupNum < 1 || backupNum > MaxBackups)
                    return;

                var lang = SharedUtilities.LoadLanguageDictionary("ModInfoBackup");
                var confirmDialog = new ContentDialog
                {
                    Title = SharedUtilities.GetTranslation(lang, "ModInfoBackup_RestoreConfirm_Title"),
                    Content = string.Format(SharedUtilities.GetTranslation(lang, "ModInfoBackup_RestoreConfirm_Message"), backupNum),
                    PrimaryButtonText = SharedUtilities.GetTranslation(lang, "Yes"),
                    CloseButtonText = SharedUtilities.GetTranslation(lang, "No"),
                    XamlRoot = this.XamlRoot
                };
                if (await confirmDialog.ShowAsync() != ContentDialogResult.Primary)
                    return;

                EnqueueRestoreBackup(backupNum, lang);
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("ModInfoBackupPage.RestoreBackupButton_Click failed: canceled");
            }
            catch (System.Exception ex)
            {
                Logger.LogError("ModInfoBackupPage.RestoreBackupButton_Click failed", ex);
            }
        }
        private int RestoreAllBackups(int backupNum, IProgress<(int current, int total)> progress)
        {
            int count = 0;
            if (!Directory.Exists(ModLibraryPath)) return count;
            
            // First, restore category preview images
            try
            {
                foreach (var categoryDir in Directory.GetDirectories(ModLibraryPath))
                {
                    if (!Directory.Exists(categoryDir)) continue;
                    
                    var categoryName = new DirectoryInfo(categoryDir).Name;
                    var catBackupZip = Path.Combine(categoryDir, $"{categoryName}_category.mib{backupNum}.zip");
                    
                    if (!File.Exists(catBackupZip)) continue;
                    
                    try
                    {
                        ArchiveHelper.ExtractToDirectory(catBackupZip, categoryDir);
                        Logger.LogInfo($"Restored category backup {backupNum} for: {categoryName}");
                    }
                    catch (Exception ex)
                    {
                        Logger.LogError($"Failed to restore category backup {backupNum} for {categoryName}", ex);
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to restore category backups", ex);
            }
            
            // Get all mod directories from all categories
            var modDirs = new List<string>();
            foreach (var categoryDir in Directory.GetDirectories(ModLibraryPath))
            {
                if (Directory.Exists(categoryDir))
                {
                    modDirs.AddRange(Directory.GetDirectories(categoryDir));
                }
            }
            
            // Use parallel processing for faster restore
            var successCount = 0;
            var processedCount = 0;
            var totalCount = modDirs.Count;
            var lockObj = new object();
            
            System.Threading.Tasks.Parallel.ForEach(modDirs, dir =>
            {
                var modName = new DirectoryInfo(dir).Name;
                var backupZip = Path.Combine(dir, $"{modName}.mib{backupNum}.zip");
                
                if (!File.Exists(backupZip))
                {
                    lock (lockObj)
                    {
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    return;
                }
                
                try
                {
                    ArchiveHelper.ExtractToDirectory(backupZip, dir);
                    
                    lock (lockObj)
                    {
                        successCount++;
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    
                    Logger.LogInfo($"Restored backup {backupNum} for mod: {modName}");
                }
                catch (Exception ex)
                {
                    lock (lockObj)
                    {
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    Logger.LogError($"Failed to restore backup {backupNum} for mod {modName}", ex);
                }
            });
            
            return successCount;
        }

        private async void DeleteBackupButton_Click(object sender, RoutedEventArgs e)
        {
            try
            {
                if (sender is not Button btn || btn.Tag is not string tag ||
                    !int.TryParse(tag, out int backupNum) || backupNum < 1 || backupNum > MaxBackups)
                    return;

                var lang = SharedUtilities.LoadLanguageDictionary("ModInfoBackup");
                var confirmDialog = new ContentDialog
                {
                    Title = SharedUtilities.GetTranslation(lang, "ModInfoBackup_DeleteConfirm_Title"),
                    Content = string.Format(SharedUtilities.GetTranslation(lang, "ModInfoBackup_DeleteConfirm_Message"), backupNum),
                    PrimaryButtonText = SharedUtilities.GetTranslation(lang, "Yes"),
                    CloseButtonText = SharedUtilities.GetTranslation(lang, "No"),
                    XamlRoot = this.XamlRoot
                };
                if (await confirmDialog.ShowAsync() != ContentDialogResult.Primary)
                    return;

                EnqueueDeleteBackup(backupNum, lang);
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("ModInfoBackupPage.DeleteBackupButton_Click failed: canceled");
            }
            catch (System.Exception ex)
            {
                Logger.LogError("ModInfoBackupPage.DeleteBackupButton_Click failed", ex);
            }
        }
        private int DeleteAllBackups(int backupNum, IProgress<(int current, int total)> progress)
        {
            int count = 0;
            if (!Directory.Exists(ModLibraryPath)) return count;
            
            // First, delete category backups
            try
            {
                foreach (var categoryDir in Directory.GetDirectories(ModLibraryPath))
                {
                    if (!Directory.Exists(categoryDir)) continue;
                    
                    var categoryName = new DirectoryInfo(categoryDir).Name;
                    var catBackupZip = Path.Combine(categoryDir, $"{categoryName}_category.mib{backupNum}.zip");
                    
                    if (File.Exists(catBackupZip))
                    {
                        try
                        {
                            File.Delete(catBackupZip);
                            Logger.LogInfo($"Deleted category backup {backupNum} for: {categoryName}");
                        }
                        catch (Exception ex)
                        {
                            Logger.LogError($"Failed to delete category backup {backupNum} for {categoryName}", ex);
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to delete category backups", ex);
            }
            
            // Get all mod directories from all categories
            var modDirs = new List<string>();
            foreach (var categoryDir in Directory.GetDirectories(ModLibraryPath))
            {
                if (Directory.Exists(categoryDir))
                {
                    modDirs.AddRange(Directory.GetDirectories(categoryDir));
                }
            }
            
            // Use parallel processing for faster deletion
            var successCount = 0;
            var processedCount = 0;
            var totalCount = modDirs.Count;
            var lockObj = new object();
            
            System.Threading.Tasks.Parallel.ForEach(modDirs, dir =>
            {
                var modName = new DirectoryInfo(dir).Name;
                var backupZip = Path.Combine(dir, $"{modName}.mib{backupNum}.zip");
                
                if (!File.Exists(backupZip))
                {
                    lock (lockObj)
                    {
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    return;
                }
                
                try
                {
                    File.Delete(backupZip);
                    
                    lock (lockObj)
                    {
                        successCount++;
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    
                    Logger.LogInfo($"Deleted backup {backupNum} for mod: {modName}");
                }
                catch (Exception ex)
                {
                    lock (lockObj)
                    {
                        processedCount++;
                        progress?.Report((processedCount, totalCount));
                    }
                    Logger.LogError($"Failed to delete backup {backupNum} for mod {modName}", ex);
                }
            });
            
            return successCount;
        }
    }
}
