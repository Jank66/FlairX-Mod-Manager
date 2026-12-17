using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Collections.Generic;
using System.IO;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Dialogs
{
    public class StarterPackDialog : ContentDialog
    {
        // GameBanana Tool IDs for each game's Starter Pack
        private static readonly Dictionary<string, int> StarterPackToolIds = new()
        {
            { "ZZMI", 20322 },
            { "WWMI", 20485 },
            { "SRMI", 20487 },
            { "GIMI", 20486 },
            { "HIMI", 20491 },
        };

        private static readonly Dictionary<string, string> _archiveKeys = new()
        {
            { "ZZMI", "SjRtQjc1dDMwQGpISTZCREBYZyFIMlNUIU1CYk8=" },
        };

        private static string? GetArchiveKey(string gameTag)
        {
            if (_archiveKeys.TryGetValue(gameTag, out var encodedKey))
            {
                try
                {
                    var bytes = Convert.FromBase64String(encodedKey);
                    return System.Text.Encoding.UTF8.GetString(bytes);
                }
                catch
                {
                    return null;
                }
            }
            return null;
        }

        internal static int? GetToolId(string gameTag)
            => StarterPackToolIds.TryGetValue(gameTag, out var id) ? id : null;

        internal static string? GetArchiveKeyForGame(string gameTag) => GetArchiveKey(gameTag);

        private readonly CheckBox _dontShowAgainCheckBox;
        private readonly string _gameTag;
        private readonly Dictionary<string, string> _lang;

        public bool DontShowAgain => _dontShowAgainCheckBox?.IsChecked ?? false;

        public StarterPackDialog(string gameTag)
        {
            _gameTag = gameTag;
            _lang = SharedUtilities.LoadLanguageDictionary();

            Title = SharedUtilities.GetTranslation(_lang, "StarterPack_Title");
            PrimaryButtonText = SharedUtilities.GetTranslation(_lang, "StarterPack_Download");
            CloseButtonText = SharedUtilities.GetTranslation(_lang, "StarterPack_NoThanks");
            DefaultButton = ContentDialogButton.Primary;

            var stackPanel = new StackPanel { Spacing = 12, MinWidth = 400 };

            var descriptionText = new TextBlock
            {
                Text = SharedUtilities.GetTranslation(_lang, "StarterPack_Description"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 8)
            };
            stackPanel.Children.Add(descriptionText);

            _dontShowAgainCheckBox = new CheckBox
            {
                Content = SharedUtilities.GetTranslation(_lang, "StarterPack_DontShowAgain"),
                Margin = new Thickness(0, 8, 0, 0)
            };
            stackPanel.Children.Add(_dontShowAgainCheckBox);

            Content = stackPanel;

            PrimaryButtonClick += OnPrimaryButtonClick;
            CloseButtonClick += OnCloseButtonClick;
        }

        /// <summary>
        /// Check if Starter Pack is available for the given game
        /// </summary>
        public static bool IsStarterPackAvailable(string gameTag)
        {
            return StarterPackToolIds.ContainsKey(gameTag);
        }

        /// <summary>
        /// Check if user has dismissed the Starter Pack dialog for this game
        /// </summary>
        public static bool IsStarterPackDismissed(string gameTag)
        {
            var dismissedGames = SettingsManager.Current.StarterPackDismissedGames ?? "";
            return dismissedGames.Contains(gameTag);
        }

        /// <summary>
        /// Mark Starter Pack as dismissed for this game
        /// </summary>
        public static void DismissStarterPack(string gameTag)
        {
            var dismissedGames = SettingsManager.Current.StarterPackDismissedGames ?? "";
            if (!dismissedGames.Contains(gameTag))
            {
                if (string.IsNullOrEmpty(dismissedGames))
                    SettingsManager.Current.StarterPackDismissedGames = gameTag;
                else
                    SettingsManager.Current.StarterPackDismissedGames = $"{dismissedGames},{gameTag}";
                SettingsManager.Save();
            }
        }

        /// <summary>
        /// Check if mods folder has no mods
        /// </summary>
        public static bool IsModsFolderEmpty(string gameTag)
        {
            try
            {
                var modsPath = AppConstants.GameConfig.GetModsPath(gameTag);
                var fullPath = PathManager.GetAbsolutePath(modsPath);

                if (!Directory.Exists(fullPath))
                    return true;

                foreach (var categoryDir in Directory.GetDirectories(fullPath))
                {
                    if (Directory.GetDirectories(categoryDir).Length > 0)
                        return false;
                }

                return true;
            }
            catch
            {
                return true;
            }
        }

        private void OnCloseButtonClick(ContentDialog sender, ContentDialogButtonClickEventArgs args)
        {
            if (_dontShowAgainCheckBox.IsChecked == true)
                DismissStarterPack(_gameTag);
        }

        private void OnPrimaryButtonClick(ContentDialog sender, ContentDialogButtonClickEventArgs args)
        {
            // The starter pack dialog is only the confirmation; all work is done by the queue.
            var queuedText = SharedUtilities.GetTranslation(
                SharedUtilities.LoadLanguageDictionary(), "Queue_Queued");
            OperationQueue.Enqueue(
                SharedUtilities.GetTranslation(_lang, "StarterPack_Title"),
                queuedText,
                context => StarterPackQueuedInstaller.InstallAsync(_gameTag, context),
                $"starterpack:{_gameTag}");
            DismissStarterPack(_gameTag);
        }
    }
}
