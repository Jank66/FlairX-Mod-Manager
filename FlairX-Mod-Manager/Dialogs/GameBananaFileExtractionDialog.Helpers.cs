using Microsoft.UI.Xaml.Controls;
using System;
using System.IO;
using System.Linq;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Dialogs
{
    public partial class GameBananaFileExtractionDialog
    {
        /// <summary>
        /// Find existing mod path by mod ID extracted from URL (handles renamed folders)
        /// </summary>
        private string? FindExistingModPathByModId(string categoryPath, string? url)
        {
            if (string.IsNullOrEmpty(url) || !Directory.Exists(categoryPath))
                return null;

            var targetModId = GameBananaService.ExtractModIdFromUrl(url);
            if (targetModId == null)
                return null;

            try
            {
                foreach (var modDir in Directory.GetDirectories(categoryPath))
                {
                    var modJsonPath = Path.Combine(modDir, "mod.json");
                    if (!File.Exists(modJsonPath))
                        continue;

                    try
                    {
                        var modJsonContent = Services.FileAccessQueue.ReadAllText(modJsonPath);
                        using var modJson = System.Text.Json.JsonDocument.Parse(modJsonContent);
                        if (modJson.RootElement.TryGetProperty("url", out var urlProp))
                        {
                            var existingUrl = urlProp.GetString();
                            var existingModId = GameBananaService.ExtractModIdFromUrl(existingUrl);

                            if (existingModId != null && existingModId == targetModId)
                            {
                                Logger.LogInfo($"Found existing mod by ID {targetModId}: {modDir}");
                                return modDir;
                            }
                        }
                    }
                    catch
                    {
                        // Skip invalid mod.json files
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Error searching for mod by ID", ex);
            }

            return null;
        }

        private void ModNameTextBox_BeforeTextChanging(TextBox sender, TextBoxBeforeTextChangingEventArgs args)
        {
            var invalidChars = Path.GetInvalidFileNameChars();
            if (args.NewText.Any(c => invalidChars.Contains(c)))
            {
                args.Cancel = true;
                sender.Text = SanitizeFileName(args.NewText);
                sender.SelectionStart = sender.Text.Length;
                ValidateInputs();
                return;
            }

            ValidateInputs();
        }

        private void ValidateInputs()
        {
            var modName = _modNameTextBox.Text.Trim();
            var category = _categoryComboBox.Text.Trim();

            bool isValid = !string.IsNullOrWhiteSpace(modName) &&
                          !string.IsNullOrWhiteSpace(category) &&
                          !IsReservedWindowsName(modName) &&
                          !IsReservedWindowsName(category);

            if (_selectedFiles != null && _selectedFiles.Count > 0)
            {
                bool hasSelectedFile = _selectedFiles.Any(f => f.IsSelected);
                isValid = isValid && hasSelectedFile;
            }

            IsPrimaryButtonEnabled = isValid;
        }
    }
}
