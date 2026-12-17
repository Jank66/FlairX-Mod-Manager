using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Threading.Tasks;
using CommunityToolkit.WinUI.Controls;

namespace FlairX_Mod_Manager.Dialogs
{
    public class ManagerUpdateDialog : ContentDialog
    {
        private ProgressBar _progressBar;
        private TextBlock _statusText;
        private string _downloadUrl;
        private string _latestVersion;
        private string? _sha256;
        private bool _clearSettings;

        public ManagerUpdateDialog(string latestVersion, string downloadUrl, string changelog = "", bool forceUpdate = false, bool clearSettings = false, string? sha256 = null)
        {
            _latestVersion = latestVersion;
            _downloadUrl = downloadUrl;
            _sha256 = sha256;
            _clearSettings = clearSettings;

            var lang = SharedUtilities.LoadLanguageDictionary();

            Title = SharedUtilities.GetTranslation(lang, "UpdateAvailable") ?? "Update Available";
            PrimaryButtonText = SharedUtilities.GetTranslation(lang, "DownloadAndInstall") ?? "Download and Install";
            CloseButtonText = SharedUtilities.GetTranslation(lang, "Cancel") ?? "Cancel";
            DefaultButton = ContentDialogButton.Primary;

            var scrollContent = new StackPanel { Spacing = 16 };

            var infoText = new TextBlock
            {
                Text = $"{SharedUtilities.GetTranslation(lang, "NewVersionAvailable") ?? "New version available"}: v{latestVersion}\n\n{SharedUtilities.GetTranslation(lang, "CurrentVersion") ?? "Current version"}: v{UpdateChecker.GetCurrentVersion()}",
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 8)
            };
            scrollContent.Children.Add(infoText);

            // Add changelog if available - use MarkdownTextBlock for rich formatting
            if (!string.IsNullOrWhiteSpace(changelog))
            {
                var changelogLabel = new TextBlock
                {
                    Text = "What's New:",
                    FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Margin = new Thickness(0, 8, 0, 4)
                };
                scrollContent.Children.Add(changelogLabel);

                var changelogMarkdown = new MarkdownTextBlock
                {
                    Text = changelog,
                    Background = null, // Transparent background
                    Margin = new Thickness(0, 0, 0, 8)
                };
                scrollContent.Children.Add(changelogMarkdown);
            }

            // Keep the status and progress bar outside the changelog ScrollViewer so the
            // progress bar stays pinned to the bottom of the dialog while long release notes scroll.
            _statusText = new TextBlock
            {
                Text = SharedUtilities.GetTranslation(lang, "ReadyToDownload") ?? "Ready to download and install update.",
                TextWrapping = TextWrapping.Wrap,
                FontSize = 12,
                Opacity = 0.7
            };

            _progressBar = new ProgressBar
            {
                Visibility = Visibility.Collapsed,
                Value = 0,
                Maximum = 100
            };

            var footer = new StackPanel
            {
                Spacing = 8,
                Margin = new Thickness(0, 8, 0, 0)
            };
            footer.Children.Add(_statusText);
            footer.Children.Add(_progressBar);

            var scrollViewer = new ScrollViewer
            {
                Content = scrollContent,
                MaxHeight = 320,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto
            };

            var layout = new Grid();
            layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(scrollViewer, 0);
            Grid.SetRow(footer, 1);
            layout.Children.Add(scrollViewer);
            layout.Children.Add(footer);

            Content = layout;

            PrimaryButtonClick += OnPrimaryButtonClick;
        }

        private async void OnPrimaryButtonClick(ContentDialog sender, ContentDialogButtonClickEventArgs args)
        {
            try
            {
                args.Cancel = true;

                var lang = SharedUtilities.LoadLanguageDictionary();

                try
                {
                    IsPrimaryButtonEnabled = false;
                    CloseButtonText = "";

                    _statusText.Text = SharedUtilities.GetTranslation(lang, "DownloadingUpdate");
                    _progressBar.Visibility = Visibility.Visible;
                    _progressBar.IsIndeterminate = false;
                    _progressBar.Value = 0;

                    var progress = new Progress<int>(percent =>
                    {
                        DispatcherQueue.TryEnqueue(() =>
                        {
                            _progressBar.Value = percent;
                        });
                    });

                    var success = await UpdateChecker.DownloadAndInstallUpdateAsync(_downloadUrl, progress,
                        clearSettings: _clearSettings, expectedSha256: _sha256);

                    if (!success)
                    {
                        _statusText.Text = SharedUtilities.GetTranslation(lang, "UpdateDownloadFailed");
                        _progressBar.Visibility = Visibility.Collapsed;
                        IsPrimaryButtonEnabled = true;
                        CloseButtonText = SharedUtilities.GetTranslation(lang, "Close");
                    }
                    // If successful, app will close and restart
                }
                catch (Exception ex)
                {
                    Logger.LogError("Failed to download update", ex);
                    _statusText.Text = $"{SharedUtilities.GetTranslation(lang, "UpdateFailed")}: {ex.Message}";
                    _progressBar.Visibility = Visibility.Collapsed;
                    IsPrimaryButtonEnabled = true;
                    CloseButtonText = SharedUtilities.GetTranslation(lang, "Close");
                }
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("ManagerUpdateDialog.OnPrimaryButtonClick failed: canceled");
            }
            catch (System.Exception ex)
            {
                Logger.LogError("ManagerUpdateDialog.OnPrimaryButtonClick failed", ex);
            }
        }
    }
}
