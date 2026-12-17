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
    public partial class GameBananaFileExtractionDialog : ContentDialog
    {
        private List<Models.GameBananaFileViewModel> _selectedFiles;
        private string _modName;
        private string _gameTag;
        private string _authorName;
        private int _modId;
        private long _dateUpdatedTimestamp;
        private ComboBox _categoryComboBox = null!;
        private ProgressBar _progressBar = null!;
        private TextBlock _statusText = null!;
        private string? _downloadedArchivePath = null;
        private string? _currentTempDir = null; // For cleanup only
        private string? _modProfileUrl;
        private TextBox _modNameTextBox = null!;
        private ProgressBar _downloadProgressBar = null!;
        private TextBlock _downloadStatusText = null!;
        private ProgressBar _extractProgressBar = null!;
        private TextBlock _extractStatusText = null!;
        private bool _downloadPreviews = false;
        private bool _cleanInstall = false;
        private bool _createBackup = false;
        private bool _keepPreviews = true;
        private bool _combinePreviews = false;
        private GameBananaService.PreviewMedia? _previewMedia;
        private string? _installedModPath = null;
        private bool _isNewModInstall = true; // Track if this is a new installation (not an update)
        private CheckBox? _downloadPreviewsCheckBox;
        private CheckBox? _cleanInstallCheckBox;
        private CheckBox? _createBackupCheckBox;
        private CheckBox? _keepPreviewsCheckBox;
        private CheckBox? _combinePreviewsCheckBox;
        private Grid? _updateOptionsGrid;
        private System.Collections.Generic.Dictionary<string, string> _lang = new();
        private bool _isNSFW = false;
        private string? _version;
        private string? _existingModPathForPreviewsOnly = null;

        // Password panel UI (shown when encrypted archive is detected)
        private StackPanel _passwordPanel = null!;
        private PasswordBox _passwordBox = null!;
        private TextBlock _passwordErrorText = null!;
        private TaskCompletionSource<string?>? _passwordTcs;

        // Event fired when mod is successfully installed
        public event EventHandler<ModInstalledEventArgs>? ModInstalled;
        
        public class ModInstalledEventArgs : EventArgs
        {
            public string? ModProfileUrl { get; set; }
            public int ModId { get; set; }
            public string? ModPath { get; set; }
            public string? Category { get; set; }
        }

        public GameBananaFileExtractionDialog(
            List<Models.GameBananaFileViewModel> selectedFiles,
            string modName,
            string gameTag,
            string? modProfileUrl = null,
            string? authorName = null,
            int modId = 0,
            long dateUpdatedTimestamp = 0,
            string? categoryName = null,
            GameBananaService.PreviewMedia? previewMedia = null,
            bool isNSFW = false,
            string? version = null,
            string? existingModPath = null,
            bool showFileSelection = false)
        {
            _selectedFiles = selectedFiles;
            _modName = modName;
            _gameTag = gameTag;
            _modProfileUrl = modProfileUrl;
            _authorName = authorName ?? "unknown";
            _modId = modId;
            _dateUpdatedTimestamp = dateUpdatedTimestamp;
            _previewMedia = previewMedia;
            _isNSFW = isNSFW;
            _version = version;
            _existingModPathForPreviewsOnly = existingModPath; // Use provided path if available

            // Load language
            _lang = SharedUtilities.LoadLanguageDictionary("GameBananaBrowser");

            Title = SharedUtilities.GetTranslation(_lang, "DownloadAndInstallMod");
            PrimaryButtonText = SharedUtilities.GetTranslation(_lang, "Start");
            SecondaryButtonText = SharedUtilities.GetTranslation(_lang, "DownloadPreviewsOnly");
            CloseButtonText = SharedUtilities.GetTranslation(_lang, "Cancel");
            DefaultButton = ContentDialogButton.Primary;
            
            // Check if this is preview-only mode (empty file list)
            bool isPreviewOnlyMode = selectedFiles.Count == 0;
            
            if (isPreviewOnlyMode)
            {
                // Preview-only mode: hide primary button, make secondary button the main action
                Title = SharedUtilities.GetTranslation(_lang, "DownloadPreviewsOnly");
                PrimaryButtonText = SharedUtilities.GetTranslation(_lang, "Cancel");
                SecondaryButtonText = SharedUtilities.GetTranslation(_lang, "DownloadPreviewsOnly");
                CloseButtonText = ""; // Hide close button to avoid double cancel
                DefaultButton = ContentDialogButton.Secondary;
                
                // Enable "Download Previews Only" button if previews are available
                IsSecondaryButtonEnabled = _previewMedia?.Images != null && _previewMedia.Images.Any(img => img.Type == "screenshot");
                IsPrimaryButtonEnabled = true; // Cancel button
            }
            else
            {
                // Normal mode: Enable "Download Previews Only" button if previews are available
                IsSecondaryButtonEnabled = _previewMedia?.Images != null && _previewMedia.Images.Any(img => img.Type == "screenshot");
            }

            // Wider dialog: name + category side by side, file rows on one line each,
            // both progress bars in one row. Fits without scrolling in the usual cases.
            Resources["ContentDialogMaxWidth"] = 760d;

            // A single file needs no choice: select it up front
            if (showFileSelection && selectedFiles.Count == 1)
            {
                selectedFiles[0].IsSelected = true;
            }

            var stackPanel = new StackPanel
            {
                Spacing = 12,
                Padding = new Thickness(0, 0, 12, 0) // Room for the scroll bar
            };

            if (!isPreviewOnlyMode)
            {
                // Mod name | Category
                var nameCategoryGrid = new Grid { ColumnSpacing = 12 };
                nameCategoryGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(3, GridUnitType.Star) });
                nameCategoryGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(2, GridUnitType.Star) });

                _modNameTextBox = new TextBox
                {
                    Header = SharedUtilities.GetTranslation(_lang, "ModName"),
                    Text = modName,
                    HorizontalAlignment = HorizontalAlignment.Stretch
                };
                _modNameTextBox.BeforeTextChanging += ModNameTextBox_BeforeTextChanging;
                _modNameTextBox.TextChanged += (s, e) => ValidateInputs();
                nameCategoryGrid.Children.Add(_modNameTextBox);

                // Load existing categories from Mods folder
                var existingCategories = new List<string>();
                var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                if (!string.IsNullOrEmpty(modsPath) && Directory.Exists(modsPath))
                {
                    existingCategories = Directory.GetDirectories(modsPath)
                        .Select(Path.GetFileName)
                        .Where(name => !string.IsNullOrEmpty(name))
                        .Cast<string>() // Cast to non-nullable after filtering
                        .OrderBy(name => name)
                        .ToList();
                }

                var initialCategory = categoryName ?? "Characters";

                _categoryComboBox = new ComboBox
                {
                    Header = SharedUtilities.GetTranslation(_lang, "Category"),
                    PlaceholderText = SharedUtilities.GetTranslation(_lang, "EnterCategoryName"),
                    IsEditable = true,
                    IsTextSearchEnabled = true,
                    ItemsSource = existingCategories,
                    HorizontalAlignment = HorizontalAlignment.Stretch
                };

                // Set Text or SelectedItem after ItemsSource is set
                if (existingCategories.Contains(initialCategory))
                {
                    _categoryComboBox.SelectedItem = initialCategory;
                }
                else
                {
                    _categoryComboBox.Text = initialCategory;
                }

                _categoryComboBox.SelectionChanged += (s, e) => ValidateInputs();

                // Force visual update after the control is loaded
                _categoryComboBox.Loaded += (s, e) =>
                {
                    if (!string.IsNullOrEmpty(_categoryComboBox.Text))
                    {
                        var text = _categoryComboBox.Text;
                        _categoryComboBox.Text = "";
                        _categoryComboBox.Text = text;
                    }
                    ValidateInputs();
                };

                _categoryComboBox.TextSubmitted += (s, e) =>
                {
                    // Sanitize category name when text is submitted
                    if (!string.IsNullOrEmpty(_categoryComboBox.Text))
                    {
                        _categoryComboBox.Text = SanitizeCategoryName(_categoryComboBox.Text);
                    }
                    ValidateInputs();
                };
                Grid.SetColumn(_categoryComboBox, 1);
                nameCategoryGrid.Children.Add(_categoryComboBox);
                stackPanel.Children.Add(nameCategoryGrid);

                // File selection
                if (showFileSelection && selectedFiles.Count > 0)
                {
                    stackPanel.Children.Add(CreateSectionLabel(
                        SharedUtilities.GetTranslation(_lang, "SelectFilesToDownload") ?? "Select Files to Download"));

                    var fileStack = new StackPanel { Spacing = 2 };
                    foreach (var file in selectedFiles)
                    {
                        fileStack.Children.Add(CreateFileRow(file));
                    }

                    var fileCard = CreateCard();
                    fileCard.Padding = new Thickness(4);
                    fileCard.Child = new ScrollViewer
                    {
                        MaxHeight = 232,
                        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                        Content = fileStack
                    };
                    stackPanel.Children.Add(fileCard);
                }
            }
            else
            {
                // Preview-only mode: create hidden controls with default values
                var sanitizedModName = SanitizeFileName(modName);
                _modNameTextBox = new TextBox { Text = sanitizedModName, Visibility = Visibility.Collapsed };
                _categoryComboBox = new ComboBox { Text = categoryName ?? "Characters", Visibility = Visibility.Collapsed };

                stackPanel.Children.Add(new TextBlock
                {
                    Text = SharedUtilities.GetTranslation(_lang, "PreviewOnlyMode_Info"),
                    TextWrapping = TextWrapping.Wrap
                });
            }

            if (!isPreviewOnlyMode)
            {
                // Options card: previews + (for updates) install and preview options
                var optionsPanel = new StackPanel { Spacing = 4 };

                // New install: previews on by default. An update turns this off again in
                // CheckIfUpdateAndShowOptions, so existing previews are not replaced unasked.
                var downloadPreviewsCheckBox = new CheckBox
                {
                    Content = SharedUtilities.GetTranslation(_lang, "DownloadPreviews"),
                    IsChecked = true
                };
                _downloadPreviews = true;
                _downloadPreviewsCheckBox = downloadPreviewsCheckBox;
                ToolTipService.SetToolTip(downloadPreviewsCheckBox,
                    SharedUtilities.GetTranslation(_lang, "DownloadPreviews_Tooltip"));
                downloadPreviewsCheckBox.Checked += (s, e) => _downloadPreviews = true;
                downloadPreviewsCheckBox.Unchecked += (s, e) => _downloadPreviews = false;
                optionsPanel.Children.Add(downloadPreviewsCheckBox);

                _updateOptionsGrid = new Grid
                {
                    ColumnSpacing = 16,
                    RowSpacing = 0,
                    Visibility = Visibility.Collapsed // Shown when an update is detected
                };
                _updateOptionsGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                _updateOptionsGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                _updateOptionsGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                _updateOptionsGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

                _cleanInstallCheckBox = new CheckBox { Content = SharedUtilities.GetTranslation(_lang, "CleanInstall"), IsChecked = false };
                ToolTipService.SetToolTip(_cleanInstallCheckBox, SharedUtilities.GetTranslation(_lang, "CleanInstall_Tooltip"));
                _cleanInstallCheckBox.Checked += (s, e) => _cleanInstall = true;
                _cleanInstallCheckBox.Unchecked += (s, e) => _cleanInstall = false;
                AddToGrid(_updateOptionsGrid, _cleanInstallCheckBox, 0, 0);

                _createBackupCheckBox = new CheckBox { Content = SharedUtilities.GetTranslation(_lang, "CreateBackup"), IsChecked = false };
                ToolTipService.SetToolTip(_createBackupCheckBox, SharedUtilities.GetTranslation(_lang, "CreateBackup_Tooltip"));
                _createBackupCheckBox.Checked += (s, e) => _createBackup = true;
                _createBackupCheckBox.Unchecked += (s, e) => _createBackup = false;
                AddToGrid(_updateOptionsGrid, _createBackupCheckBox, 1, 0);

                _keepPreviewsCheckBox = new CheckBox { Content = SharedUtilities.GetTranslation(_lang, "KeepPreviews"), IsChecked = true };
                ToolTipService.SetToolTip(_keepPreviewsCheckBox, SharedUtilities.GetTranslation(_lang, "KeepPreviews_Tooltip"));
                _keepPreviewsCheckBox.Checked += (s, e) => _keepPreviews = true;
                _keepPreviewsCheckBox.Unchecked += (s, e) => _keepPreviews = false;
                AddToGrid(_updateOptionsGrid, _keepPreviewsCheckBox, 0, 1);

                _combinePreviewsCheckBox = new CheckBox { Content = SharedUtilities.GetTranslation(_lang, "CombinePreviews"), IsChecked = false };
                ToolTipService.SetToolTip(_combinePreviewsCheckBox, SharedUtilities.GetTranslation(_lang, "CombinePreviews_Tooltip"));
                _combinePreviewsCheckBox.Checked += (s, e) => _combinePreviews = true;
                _combinePreviewsCheckBox.Unchecked += (s, e) => _combinePreviews = false;
                AddToGrid(_updateOptionsGrid, _combinePreviewsCheckBox, 1, 1);

                optionsPanel.Children.Add(_updateOptionsGrid);

                var optionsCard = CreateCard();
                optionsCard.Padding = new Thickness(16, 8, 16, 8);
                optionsCard.Child = optionsPanel;
                stackPanel.Children.Add(optionsCard);
            }
            else
            {
                // In preview-only mode, always download previews and replace the old set.
                // "Combine previews" belongs to the full install/update options; offering it
                // here only made the dialog ambiguous.
                _downloadPreviews = true;
                _combinePreviews = false;
            }

            // Password panel (hidden until encrypted archive is detected)
            _passwordBox = new PasswordBox
            {
                PlaceholderText = SharedUtilities.GetTranslation(_lang, "ArchivePassword_Placeholder"),
                HorizontalAlignment = HorizontalAlignment.Stretch
            };

            _passwordErrorText = new TextBlock
            {
                Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["SystemFillColorCriticalBrush"],
                FontSize = 12,
                Opacity = 0
            };

            _passwordPanel = new StackPanel
            {
                Spacing = 4,
                Visibility = Visibility.Collapsed
            };
            _passwordPanel.Children.Add(CreateSectionLabel(SharedUtilities.GetTranslation(_lang, "ArchivePassword_Label")));
            _passwordPanel.Children.Add(new TextBlock
            {
                Text = SharedUtilities.GetTranslation(_lang, "ArchivePassword_Description"),
                FontSize = 12,
                Opacity = 0.7,
                TextWrapping = TextWrapping.Wrap
            });
            _passwordPanel.Children.Add(_passwordBox);
            _passwordPanel.Children.Add(_passwordErrorText);
            stackPanel.Children.Add(_passwordPanel);

            // Progress: download | extract in one row
            var progressGrid = new Grid { ColumnSpacing = 16, Margin = new Thickness(0, 4, 0, 0) };
            progressGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            progressGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            _downloadStatusText = new TextBlock
            {
                Text = SharedUtilities.GetTranslation(_lang, "Download"),
                FontSize = 12,
                Opacity = 0.7,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            _downloadProgressBar = new ProgressBar
            {
                IsIndeterminate = false,
                Value = 0,
                HorizontalAlignment = HorizontalAlignment.Stretch
            };
            var downloadColumn = new StackPanel { Spacing = 6 };
            downloadColumn.Children.Add(_downloadStatusText);
            downloadColumn.Children.Add(_downloadProgressBar);
            if (isPreviewOnlyMode) Grid.SetColumnSpan(downloadColumn, 2);
            progressGrid.Children.Add(downloadColumn);

            _extractStatusText = new TextBlock
            {
                Text = SharedUtilities.GetTranslation(_lang, "Extract"),
                FontSize = 12,
                Opacity = 0.7,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            _extractProgressBar = new ProgressBar
            {
                IsIndeterminate = false,
                Value = 0,
                HorizontalAlignment = HorizontalAlignment.Stretch
            };
            var extractColumn = new StackPanel
            {
                Spacing = 6,
                Visibility = isPreviewOnlyMode ? Visibility.Collapsed : Visibility.Visible
            };
            extractColumn.Children.Add(_extractStatusText);
            extractColumn.Children.Add(_extractProgressBar);
            Grid.SetColumn(extractColumn, 1);
            progressGrid.Children.Add(extractColumn);
            stackPanel.Children.Add(progressGrid);

            // Keep old progress for compatibility (hidden)
            _statusText = new TextBlock { Visibility = Visibility.Collapsed };
            _progressBar = new ProgressBar { Visibility = Visibility.Collapsed };

            Content = new ScrollViewer
            {
                Content = stackPanel,
                MaxHeight = 640,
                Width = 680,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled
            };

            // Force TextBox to update its display
            if (_modNameTextBox != null && !string.IsNullOrEmpty(modName))
            {
                // Sanitize the mod name to ensure it's valid for folder names
                var sanitizedModName = SanitizeFileName(modName);
                _modNameTextBox.Text = sanitizedModName;
                _modNameTextBox.UpdateLayout();
                ValidateInputs(); // Enable Start button after setting text
            }

            // Check if this is an update and show appropriate checkboxes
            // Sanitize category name for folder lookup
            var normalizedCategory = SanitizeCategoryName(categoryName ?? "Characters");
            CheckIfUpdateAndShowOptions(normalizedCategory);

            // Validate inputs on initialization
            ValidateInputs();

            // Handle primary button click
            PrimaryButtonClick += OnPrimaryButtonClick;
            
            // Handle secondary button click (Download Previews Only)
            SecondaryButtonClick += OnSecondaryButtonClick;
        }

        private static void AddToGrid(Grid grid, FrameworkElement element, int column, int row)
        {
            Grid.SetColumn(element, column);
            Grid.SetRow(element, row);
            grid.Children.Add(element);
        }

        private static TextBlock CreateSectionLabel(string text) => new TextBlock
        {
            Text = text,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold
        };

        /// <summary>Card surface with theme brushes (resolved per element theme, not app theme).</summary>
        private static Border CreateCard()
        {
            return (Border)Microsoft.UI.Xaml.Markup.XamlReader.Load(
                "<Border xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' " +
                "Background='{ThemeResource CardBackgroundFillColorDefaultBrush}' " +
                "BorderBrush='{ThemeResource CardStrokeColorDefaultBrush}' " +
                "BorderThickness='1' CornerRadius='{StaticResource ControlCornerRadius}'/>");
        }

        /// <summary>
        /// One line per file: checkbox + name, size / downloads / date on the right,
        /// optional description (max two lines) underneath.
        /// </summary>
        private CheckBox CreateFileRow(Models.GameBananaFileViewModel file)
        {
            var grid = new Grid { ColumnSpacing = 12 };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            grid.Children.Add(new TextBlock
            {
                Text = file.FileName,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center
            });

            var dateAdded = DateTimeOffset.FromUnixTimeSeconds(file.DateAdded).LocalDateTime;
            var meta = new TextBlock
            {
                Text = $"{file.FileSizeFormatted}  ·  {file.DownloadCount:N0} {SharedUtilities.GetTranslation(_lang, "Downloads").TrimEnd(':', ' ').ToLowerInvariant()}  ·  {dateAdded:d MMM yyyy}",
                FontSize = 12,
                Opacity = 0.6,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(meta, 1);
            grid.Children.Add(meta);

            if (!string.IsNullOrWhiteSpace(file.Description))
            {
                var desc = new TextBlock
                {
                    Text = file.Description,
                    FontSize = 12,
                    Opacity = 0.7,
                    TextWrapping = TextWrapping.Wrap,
                    MaxLines = 2,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                    Margin = new Thickness(0, 2, 0, 0)
                };
                Grid.SetRow(desc, 1);
                Grid.SetColumnSpan(desc, 2);
                grid.Children.Add(desc);
            }

            var checkBox = new CheckBox
            {
                IsChecked = file.IsSelected,
                Content = grid,
                Padding = new Thickness(8, 6, 8, 6),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch
            };
            checkBox.Checked += (s, e) => { file.IsSelected = true; ValidateInputs(); };
            checkBox.Unchecked += (s, e) => { file.IsSelected = false; ValidateInputs(); };
            return checkBox;
        }
    }
}

