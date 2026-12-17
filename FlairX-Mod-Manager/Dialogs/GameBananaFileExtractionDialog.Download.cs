using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace FlairX_Mod_Manager.Dialogs
{
    public partial class GameBananaFileExtractionDialog
    {

        private void CheckIfUpdateAndShowOptions(string category)
        {
            try
            {
                // Check if this is preview-only mode (empty file list)
                bool isPreviewOnlyMode = _selectedFiles.Count == 0;
                
                // If existingModPath was provided in constructor, use it directly
                if (!string.IsNullOrEmpty(_existingModPathForPreviewsOnly) && Directory.Exists(_existingModPathForPreviewsOnly))
                {
                    // Show update-specific options grid only in normal mode
                    if (!isPreviewOnlyMode && _updateOptionsGrid != null)
                        _updateOptionsGrid.Visibility = Visibility.Visible;

                    // Update: previews are off by default (the mod already has its own)
                    if (!isPreviewOnlyMode && _downloadPreviewsCheckBox != null)
                        _downloadPreviewsCheckBox.IsChecked = false;
                    
                    Title = isPreviewOnlyMode ? 
                        SharedUtilities.GetTranslation(_lang, "DownloadPreviewsOnly") :
                        SharedUtilities.GetTranslation(_lang, "DownloadAndUpdateMod");
                    Logger.LogInfo($"Update detected for mod (from provided path): {_existingModPathForPreviewsOnly}");
                    
                    // Use existing folder name instead of GameBanana name
                    var existingFolderName = Path.GetFileName(_existingModPathForPreviewsOnly);
                    // Remove DISABLED_ prefix if present
                    if (existingFolderName.StartsWith("DISABLED_", StringComparison.OrdinalIgnoreCase))
                    {
                        existingFolderName = existingFolderName.Substring(9);
                    }
                    // Sanitize folder name to ensure it's valid
                    var sanitizedFolderName = SanitizeFileName(existingFolderName);
                    _modNameTextBox.Text = sanitizedFolderName;
                    ValidateInputs(); // Enable Start button
                    Logger.LogInfo($"Using existing folder name: {sanitizedFolderName}");
                    
                    // Update category to where mod actually is
                    var existingCategory = Path.GetFileName(Path.GetDirectoryName(_existingModPathForPreviewsOnly));
                    if (!string.IsNullOrEmpty(existingCategory))
                    {
                        _categoryComboBox.Text = existingCategory;
                        Logger.LogInfo($"Using existing category: {existingCategory}");
                    }
                    
                    // Enable "Download Previews Only" button if previews are available
                    if (_previewMedia?.Images != null && _previewMedia.Images.Any(img => img.Type == "screenshot"))
                    {
                        IsSecondaryButtonEnabled = true;
                        Logger.LogInfo($"Previews available for download-only option");
                    }
                    return;
                }
                
                // Get mod library path
                var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                if (string.IsNullOrEmpty(modsPath) || !Directory.Exists(modsPath))
                    return;

                // Search ALL categories for existing mod by ID (user may have moved it)
                string? existingModPath = null;
                string? foundInCategory = null;
                
                foreach (var categoryDir in Directory.GetDirectories(modsPath))
                {
                    var found = FindExistingModPathByModId(categoryDir, _modProfileUrl);
                    if (!string.IsNullOrEmpty(found))
                    {
                        existingModPath = found;
                        foundInCategory = Path.GetFileName(categoryDir);
                        break;
                    }
                }

                // Check if mod exists - this is an update
                if (!string.IsNullOrEmpty(existingModPath) && Directory.Exists(existingModPath))
                {
                    // Show update-specific options grid only in normal mode
                    if (!isPreviewOnlyMode && _updateOptionsGrid != null)
                        _updateOptionsGrid.Visibility = Visibility.Visible;

                    // Update: previews are off by default (the mod already has its own)
                    if (!isPreviewOnlyMode && _downloadPreviewsCheckBox != null)
                        _downloadPreviewsCheckBox.IsChecked = false;
                    
                    Title = isPreviewOnlyMode ? 
                        SharedUtilities.GetTranslation(_lang, "DownloadPreviewsOnly") :
                        SharedUtilities.GetTranslation(_lang, "DownloadAndUpdateMod");
                    Logger.LogInfo($"Update detected for mod: {existingModPath}");
                    
                    // Use existing folder name instead of GameBanana name
                    var existingFolderName = Path.GetFileName(existingModPath);
                    // Remove DISABLED_ prefix if present
                    if (existingFolderName.StartsWith("DISABLED_", StringComparison.OrdinalIgnoreCase))
                    {
                        existingFolderName = existingFolderName.Substring(9);
                    }
                    // Sanitize folder name to ensure it's valid
                    var sanitizedFolderName = SanitizeFileName(existingFolderName);
                    _modNameTextBox.Text = sanitizedFolderName;
                    ValidateInputs(); // Enable Start button
                    Logger.LogInfo($"Using existing folder name: {sanitizedFolderName}");
                    
                    // Update category to where mod actually is
                    if (!string.IsNullOrEmpty(foundInCategory))
                    {
                        _categoryComboBox.Text = foundInCategory;
                        Logger.LogInfo($"Using existing category: {foundInCategory}");
                    }
                    
                    // Enable "Download Previews Only" button if previews are available
                    if (_previewMedia?.Images != null && _previewMedia.Images.Any(img => img.Type == "screenshot"))
                    {
                        _existingModPathForPreviewsOnly = existingModPath;
                        IsSecondaryButtonEnabled = true;
                        Logger.LogInfo($"Previews available for download-only option");
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to check if update", ex);
            }
        }

        private async Task DownloadPreviewImagesAsync(string modPath)
        {
            try
            {
                if (_previewMedia?.Images == null) return;

                _downloadStatusText.Text = SharedUtilities.GetTranslation(_lang, "DownloadingPreviews");
                _downloadProgressBar.IsIndeterminate = true;

                int startIndex = 0;

                // Delete old preview images (all variants) unless combining
                if (!_combinePreviews)
                {
                    try
                    {
                        var oldPreviews = Directory.GetFiles(modPath)
                            .Where(f => 
                            {
                                var fileName = Path.GetFileName(f).ToLower();
                                return (fileName.StartsWith("preview") || IsMinitileFile(fileName)) && 
                                       IsImageFile(f);
                            });
                        
                        foreach (var oldPreview in oldPreviews)
                        {
                            try
                            {
                                File.Delete(oldPreview);
                                Logger.LogInfo($"Deleted old preview: {oldPreview}");
                            }
                            catch (Exception ex)
                            {
                                Logger.LogError($"Failed to delete old preview: {oldPreview}", ex);
                            }
                        }
                    }
                    catch (Exception ex)
                    {
                        Logger.LogError("Failed to delete old previews", ex);
                    }
                }
                else
                {
                    // Find next available preview number
                    var existingPreviews = Directory.GetFiles(modPath)
                        .Where(f => 
                        {
                            var fileName = Path.GetFileName(f).ToLower();
                            return fileName.StartsWith("preview") && 
                                   IsImageFile(f);
                        })
                        .Select(f => Path.GetFileName(f))
                        .ToList();

                    // Extract numbers from existing preview files
                    var existingNumbers = new List<int>();
                    foreach (var preview in existingPreviews)
                    {
                        var match = System.Text.RegularExpressions.Regex.Match(preview, @"preview-?(\d+)", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
                        if (match.Success && int.TryParse(match.Groups[1].Value, out int num))
                        {
                            existingNumbers.Add(num);
                        }
                        else if (preview.ToLower() == "preview.jpg" || preview.ToLower() == "preview.png")
                        {
                            existingNumbers.Add(0);
                        }
                    }

                    startIndex = existingNumbers.Count > 0 ? existingNumbers.Max() + 1 : 0;
                    Logger.LogInfo($"Combining previews - starting from index {startIndex}");
                }

                var screenshots = _previewMedia.Images.Where(img => img.Type == "screenshot").ToList();
                if (screenshots.Count == 0) return;

                _downloadProgressBar.IsIndeterminate = false;
                _downloadProgressBar.Value = 0;

                var httpClient = SharedHttpClient.Instance;
                
                const int maxConcurrent = 4;
                using var semaphore = new System.Threading.SemaphoreSlim(maxConcurrent, maxConcurrent);
                int completed = 0;

                var tasks = screenshots.Select(async (screenshot, i) =>
                {
                    await semaphore.WaitAsync();
                    try
                    {
                        var imageUrl = $"{screenshot.BaseUrl}/{screenshot.File}";
                        var urlPath = new Uri(imageUrl).AbsolutePath;
                        var fileExtension = Path.GetExtension(urlPath);
                        if (string.IsNullOrEmpty(fileExtension))
                            fileExtension = ".jpg";

                        var fileName = $"preview{(startIndex + i + 1):D3}{fileExtension}";
                        var filePath = Path.Combine(modPath, fileName);

                        var imageBytes = await httpClient.GetByteArrayAsync(imageUrl);
                        await File.WriteAllBytesAsync(filePath, imageBytes);
                        Logger.LogInfo($"Downloaded: {fileName}");
                    }
                    catch (Exception ex)
                    {
                        Logger.LogError($"Failed to download preview image {i + 1}", ex);
                    }
                    finally
                    {
                        semaphore.Release();
                        var done = System.Threading.Interlocked.Increment(ref completed);
                        _downloadStatusText.DispatcherQueue.TryEnqueue(() =>
                        {
                            _downloadStatusText.Text = string.Format(
                                SharedUtilities.GetTranslation(_lang, "DownloadingPreviews_Progress"),
                                done, screenshots.Count);
                            _downloadProgressBar.Value = (double)done / screenshots.Count * 100;
                        });
                    }
                });

                await Task.WhenAll(tasks);

                _downloadProgressBar.Value = 100;
                _downloadStatusText.Text = SharedUtilities.GetTranslation(_lang, "DownloadComplete");
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to download preview images", ex);
            }
        }
    }
}
