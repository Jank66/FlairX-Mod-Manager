using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Threading.Tasks;
using System.Linq;
using System.Diagnostics;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class StatusKeeperBackupPage : Page
    {
        private StatusKeeperSettings _settings = new();
        
        public StatusKeeperBackupPage()
        {
            this.InitializeComponent();
            UpdateTexts();
            UpdateButtonStates();
        }

        private void UpdateTexts()
        {
            var lang = SharedUtilities.LoadLanguageDictionary("StatusKeeper");
            
            // Create backup card
            CreateBackupLabel.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CreateBackup_Label");
            CreateBackupDescription.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CreateBackup_Description");
            // Button text is handled by UpdateButtonStates()
            
            // Check backup card
            CheckBackupLabel.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackup_Label");
            CheckBackupDescription.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackup_Description");
            // Button text is handled by UpdateButtonStates()
            
            // Restore backup card
            RestoreBackupLabel.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_RestoreBackup_Label");
            RestoreBackupDescription.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_RestoreBackup_Description");
            // Button text is handled by UpdateButtonStates()
            
            // Delete backups card
            DeleteBackupsLabel.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_DeleteBackups_Label");
            DeleteBackupsDescription.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_DeleteBackups_Description");
            // Button text is handled by UpdateButtonStates()
        }
        
        /// <summary>
        /// Refreshes action labels and hides the legacy per-card progress UI; progress and
        /// cancellation are shown by the global operation queue.
        /// </summary>
        private void UpdateButtonStates()
        {
            var lang = SharedUtilities.LoadLanguageDictionary("StatusKeeper");

            if (CreateBackupButton != null && CreateBackupButtonText != null)
            {
                CreateBackupButton.IsEnabled = true;
                CreateBackupButtonText.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CreateBackup_Button");
            }
            if (CheckBackupButton != null && CheckBackupButtonText != null)
            {
                CheckBackupButton.IsEnabled = true;
                CheckBackupButtonText.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_CheckBackups_Button");
            }
            if (RestoreBackupButton != null && RestoreBackupButtonText != null)
            {
                RestoreBackupButton.IsEnabled = true;
                RestoreBackupButtonText.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_RestoreBackup_Button");
            }
            if (DeleteBackupsButton != null && DeleteBackupsButtonText != null)
            {
                DeleteBackupsButton.IsEnabled = true;
                DeleteBackupsButtonText.Text = SharedUtilities.GetTranslation(lang, "StatusKeeper_DeleteBackups_Button");
            }

            if (CreateBackupProgressBar != null) CreateBackupProgressBar.Visibility = Visibility.Collapsed;
            if (CreateBackupStatusText != null) CreateBackupStatusText.Visibility = Visibility.Collapsed;
            if (CheckBackupProgressBar != null) CheckBackupProgressBar.Visibility = Visibility.Collapsed;
            if (CheckBackupStatusText != null) CheckBackupStatusText.Visibility = Visibility.Collapsed;
            if (RestoreBackupProgressBar != null) RestoreBackupProgressBar.Visibility = Visibility.Collapsed;
            if (RestoreBackupStatusText != null) RestoreBackupStatusText.Visibility = Visibility.Collapsed;
            if (DeleteBackupsProgressBar != null) DeleteBackupsProgressBar.Visibility = Visibility.Collapsed;
            if (DeleteBackupsStatusText != null) DeleteBackupsStatusText.Visibility = Visibility.Collapsed;
        }
        protected override void OnNavigatedTo(NavigationEventArgs e)
        {
            base.OnNavigatedTo(e);
            if (e.Parameter is StatusKeeperSettings settings)
            {
                _settings = settings;
            }
        }

        private void CreateBackupButton_Click(object sender, RoutedEventArgs e) =>
            EnqueueCreateStatusKeeperBackup(SharedUtilities.LoadLanguageDictionary("StatusKeeper"));

        private async void RestoreBackupButton_Click(object sender, RoutedEventArgs e)
        {
            var lang = SharedUtilities.LoadLanguageDictionary("StatusKeeper");
            var mainLang = SharedUtilities.LoadLanguageDictionary();
            var confirmDialog = new ContentDialog
            {
                Title = SharedUtilities.GetTranslation(lang, "StatusKeeper_ConfirmRestore_Title"),
                Content = SharedUtilities.GetTranslation(lang, "StatusKeeper_ConfirmRestore_Message"),
                PrimaryButtonText = SharedUtilities.GetTranslation(mainLang, "Continue"),
                CloseButtonText = SharedUtilities.GetTranslation(mainLang, "Cancel"),
                XamlRoot = this.XamlRoot
            };
            if (await confirmDialog.ShowAsync() == ContentDialogResult.Primary)
                EnqueueRestoreStatusKeeperBackup(lang);
        }

        private async void DeleteBackupsButton_Click(object sender, RoutedEventArgs e)
        {
            var lang = SharedUtilities.LoadLanguageDictionary("StatusKeeper");
            var mainLang = SharedUtilities.LoadLanguageDictionary();
            var confirmDialog = new ContentDialog
            {
                Title = SharedUtilities.GetTranslation(lang, "StatusKeeper_ConfirmDelete_Title"),
                Content = SharedUtilities.GetTranslation(lang, "StatusKeeper_ConfirmDelete_Message"),
                PrimaryButtonText = SharedUtilities.GetTranslation(mainLang, "Continue"),
                CloseButtonText = SharedUtilities.GetTranslation(mainLang, "Cancel"),
                XamlRoot = this.XamlRoot
            };
            if (await confirmDialog.ShowAsync() == ContentDialogResult.Primary)
                EnqueueDeleteStatusKeeperBackups(lang);
        }

        private void CheckBackupButton_Click(object sender, RoutedEventArgs e) =>
            EnqueueCheckStatusKeeperBackups(SharedUtilities.LoadLanguageDictionary("StatusKeeper"));

        // ==================== BACKUP OPERATIONS ====================
        private void BackupIniFiles(string dir, ref int backupCount, ref int skipCount)
        {
            if (!Directory.Exists(dir)) return;

            try
            {
                var items = Directory.GetFileSystemEntries(dir);

                foreach (var item in items)
                {
                    if (Directory.Exists(item))
                    {
                        // Process all directories including DISABLED_ (backup everything)
                        BackupIniFiles(item, ref backupCount, ref skipCount);
                    }
                    else if (File.Exists(item) && item.ToLower().EndsWith(".ini"))
                    {
                        var fileName = Path.GetFileName(item);

                        // Skip files with "disabled", "_lod1.ini", or "_lod2.ini" in the name (case-insensitive)
                        var lowerFileName = fileName.ToLower();
                        if (lowerFileName.Contains("disabled") || 
                            lowerFileName.Contains("_lod1.ini") || 
                            lowerFileName.Contains("_lod2.ini") ||
                            lowerFileName.Contains("_lod"))
                        {
                            skipCount++;
                            continue;
                        }

                        // Generate backup filename with .msk extension
                        var backupFileName = fileName + ".msk";
                        var backupFilePath = Path.Combine(Path.GetDirectoryName(item) ?? "", backupFileName);

                        // Skip if backup already exists (prevent duplicates)
                        if (File.Exists(backupFilePath))
                        {
                            skipCount++;
                            continue;
                        }

                        try
                        {
                            // Copy INI file to .msk backup file
                            File.Copy(item, backupFilePath);
                            backupCount++;
                        }
                        catch (Exception err)
                        {
                            Logger.LogStatusKeeperError($"Failed to backup {item}: {err.Message}");
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogStatusKeeperError($"Error in BackupIniFiles for {dir}: {ex.Message}");
            }
        }

        private void RestoreFromBackups(string dir, ref int restoreCount, ref int skipCount)
        {
            if (!Directory.Exists(dir)) return;

            try
            {
                var items = Directory.GetFileSystemEntries(dir);

                foreach (var item in items)
                {
                    if (Directory.Exists(item))
                    {
                        // Restore ALL backups, including in DISABLED_ directories
                        RestoreFromBackups(item, ref restoreCount, ref skipCount);
                    }
                    else if (File.Exists(item) && item.ToLower().EndsWith(".msk"))
                    {
                        // Calculate original INI filename by removing .msk extension
                        var originalFileName = Path.GetFileNameWithoutExtension(item);
                        var originalFilePath = Path.Combine(Path.GetDirectoryName(item) ?? "", originalFileName);

                        try
                        {
                            // Copy .msk file back to original .ini filename
                            File.Copy(item, originalFilePath, true);
                            restoreCount++;
                        }
                        catch (Exception err)
                        {
                            Logger.LogStatusKeeperError($"Failed to restore {item}: {err.Message}");
                            skipCount++;
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogStatusKeeperError($"Error in RestoreFromBackups for {dir}: {ex.Message}");
            }
        }

        private void DeleteBackups(string dir, ref int deleteCount)
        {
            if (!Directory.Exists(dir)) return;

            try
            {
                var items = Directory.GetFileSystemEntries(dir);

                foreach (var item in items)
                {
                    if (Directory.Exists(item))
                    {
                        // Delete ALL backups, including in DISABLED_ directories
                        DeleteBackups(item, ref deleteCount);
                    }
                    else if (File.Exists(item) && item.ToLower().EndsWith(".msk"))
                    {
                        try
                        {
                            // Permanently delete the backup file
                            File.Delete(item);
                            deleteCount++;
                        }
                        catch (Exception err)
                        {
                            Logger.LogStatusKeeperError($"Failed to delete {item}: {err.Message}");
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogStatusKeeperError($"Error in DeleteBackups for {dir}: {ex.Message}");
            }
        }


    }
}
