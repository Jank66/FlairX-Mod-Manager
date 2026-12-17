using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Pages;

namespace FlairX_Mod_Manager
{
    /// <summary>
    /// MainWindow partial class - Sliding panels functionality
    /// </summary>
    public sealed partial class MainWindow : Window
    {
        private void ShowSettingsPanel()
        {
            // Suppress menu regeneration while settings panel is open
            if (App.Current is App app && app.MainWindow is MainWindow mainWindow)
            {
                mainWindow._suppressMenuRegeneration = true;
            }
            
            var settingsControl = new SettingsUserControl();
            ShowSlidingPanel(settingsControl, "Settings");
        }

        public void NavigateToGBAuthorUpdate()
        {
            // Suppress menu regeneration while settings panel is open
            if (App.Current is App app && app.MainWindow is MainWindow mainWindow)
            {
                mainWindow._suppressMenuRegeneration = true;
            }

            var settingsControl = new SettingsUserControl();
            ShowSlidingPanel(settingsControl, "Settings");

            // After Loaded, simulate clicking the GBAuthorUpdate tab
            // This triggers SelectionChanged exactly like a user click would
            settingsControl.Loaded += (s, e) =>
            {
                settingsControl.SelectGBAuthorUpdateTab();
            };
        }

        private void ShowPresetsPanel()
        {
            var presetsControl = new PresetsUserControl();
            ShowSlidingPanel(presetsControl, "Presets");
        }

        public void ShowModDetailPanel(string modDirectory)
        {
            var modDetailControl = new ModDetailUserControl();
            _ = modDetailControl.LoadModDetails(modDirectory);
            ShowSlidingPanel(modDetailControl, "Mod Details");
        }

        public void NavigateToModDetails(string modDirectory)
        {
            // Same as ShowModDetailPanel - opens mod details in a new sliding panel
            // This will overlay on top of any existing panels (like Presets)
            ShowModDetailPanel(modDirectory);
        }

        public GameBananaBrowserUserControl ShowGameBananaBrowserPanel(string gameTag, string? modUrl = null, string? sourceModPath = null)
        {
            var browserControl = new GameBananaBrowserUserControl(gameTag, modUrl, sourceModPath);
            var lang = SharedUtilities.LoadLanguageDictionary("GameBananaBrowser");
            var gameName = gameTag switch
            {
                "ZZMI" => "Zenless Zone Zero",
                "GIMI" => "Genshin Impact",
                "HIMI" => "Honkai Impact 3rd",
                "WWMI" => "Wuthering Waves",
                "SRMI" => "Honkai Star Rail",
                "EFMI" => "Arknights: Endfield",
                _ => "Game"
            };
            var title = string.Format(SharedUtilities.GetTranslation(lang, "BrowseTitle"), gameName);
            ShowSlidingPanel(browserControl, title);
            return browserControl;
        }
        
        public void ShowImagePreviewPanel(System.Collections.Generic.List<string> imagePaths, int startIndex = 0, string title = "Preview")
        {
            var previewControl = new ImagePreviewUserControl();
            previewControl.LoadImages(imagePaths, startIndex, title);
            ShowSlidingPanel(previewControl, title);
        }



        /// <summary>
        /// Re-applies the panel material to every open sliding panel. Called after a theme or
        /// backdrop change so the panels always match the window.
        /// </summary>
        public void UpdateSlidingPanelTheme()
        {
            try
            {
                foreach (var overlay in _openPanelOverlays.ToList())
                {
                    foreach (var container in overlay.Children.OfType<Border>())
                    {
                        ApplyPanelChrome(container);
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("PANEL: Failed to update sliding panel theme", ex);
            }
        }

        /// <summary>
        /// Panel material follows the backdrop setting:
        /// None = solid, Mica / Mica Alt = dense frosted surface in the Mica tone,
        /// Acrylic = standard in-app acrylic, Acrylic Thin = light, see-through acrylic.
        /// The theme comes from the panel itself (ActualTheme), so Auto follows the system.
        /// </summary>
        private void ApplyPanelChrome(Border container)
        {
            bool isDark = container.ActualTheme == ElementTheme.Dark;
            if (container.ActualTheme == ElementTheme.Default && this.Content is FrameworkElement root)
            {
                isDark = root.ActualTheme == ElementTheme.Dark;
            }

            container.Background = CreatePanelBackground(isDark);
            container.BorderBrush = new SolidColorBrush(isDark
                ? Microsoft.UI.ColorHelper.FromArgb(0x30, 0xFF, 0xFF, 0xFF)
                : Microsoft.UI.ColorHelper.FromArgb(0x24, 0x00, 0x00, 0x00));
        }

        private static Brush CreatePanelBackground(bool isDark)
        {
            static Windows.UI.Color Rgb(byte r, byte g, byte b) => Microsoft.UI.ColorHelper.FromArgb(0xFF, r, g, b);

            string backdrop = SettingsManager.Current.BackdropEffect ?? "AcrylicThin";
            switch (backdrop)
            {
                case "None":
                    return new SolidColorBrush(isDark ? Rgb(0x20, 0x20, 0x20) : Rgb(0xF3, 0xF3, 0xF3));

                case "Mica":
                    return new AcrylicBrush
                    {
                        TintColor = isDark ? Rgb(0x20, 0x20, 0x20) : Rgb(0xF3, 0xF3, 0xF3),
                        TintOpacity = 0.8,
                        TintLuminosityOpacity = 1.0,
                        FallbackColor = isDark ? Rgb(0x20, 0x20, 0x20) : Rgb(0xF3, 0xF3, 0xF3)
                    };

                case "MicaAlt":
                    return new AcrylicBrush
                    {
                        TintColor = isDark ? Rgb(0x0A, 0x0A, 0x0A) : Rgb(0xDA, 0xDA, 0xDA),
                        TintOpacity = 0.8,
                        TintLuminosityOpacity = 1.0,
                        FallbackColor = isDark ? Rgb(0x0A, 0x0A, 0x0A) : Rgb(0xDA, 0xDA, 0xDA)
                    };

                case "Acrylic":
                    return new AcrylicBrush
                    {
                        TintColor = isDark ? Rgb(0x2C, 0x2C, 0x2C) : Rgb(0xFC, 0xFC, 0xFC),
                        TintOpacity = isDark ? 0.15 : 0.0,
                        TintLuminosityOpacity = isDark ? 0.96 : 0.85,
                        FallbackColor = isDark ? Rgb(0x2C, 0x2C, 0x2C) : Rgb(0xF9, 0xF9, 0xF9)
                    };

                default: // AcrylicThin
                    return new AcrylicBrush
                    {
                        TintColor = isDark ? Rgb(0x54, 0x54, 0x54) : Rgb(0xD3, 0xD3, 0xD3),
                        TintOpacity = 0.0,
                        TintLuminosityOpacity = isDark ? 0.64 : 0.44,
                        FallbackColor = isDark ? Rgb(0x54, 0x54, 0x54) : Rgb(0xD3, 0xD3, 0xD3)
                    };
            }
        }



        /// <summary>
        /// Closes the panel that hosts <paramref name="userControl"/>, immediately.
        /// </summary>
        public void CloseSlidingPanelFor(UserControl userControl)
        {
            try
            {
                var overlay = _openPanelOverlays
                    .FirstOrDefault(o => FindUserControlsInOverlay<UserControl>(o).Contains(userControl));

                if (overlay == null)
                {
                    return;
                }

                _openPanelOverlays.Remove(overlay);

                if (_openPanelOverlays.Count == 0 && GameSelectionComboBox != null)
                {
                    GameSelectionComboBox.IsEnabled = true;
                }

                if (overlay.Parent is not Panel parent)
                {
                    return;
                }

                // Same slide-out (250 ms, cubic ease-in) the other panels use, so closing this one
                // does not look different from closing the mod detail or browser panels.
                var slideTransform = new Microsoft.UI.Xaml.Media.TranslateTransform();
                overlay.RenderTransform = slideTransform;

                var slideOut = new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation
                {
                    From = 0,
                    To = overlay.ActualWidth > 0 ? overlay.ActualWidth : 800,
                    Duration = new Duration(TimeSpan.FromMilliseconds(250)),
                    EasingFunction = new Microsoft.UI.Xaml.Media.Animation.CubicEase
                    {
                        EasingMode = Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseIn
                    }
                };

                Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(slideOut, slideTransform);
                Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(slideOut, "X");

                var storyboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
                storyboard.Children.Add(slideOut);
                storyboard.Completed += (_, _) => parent.Children.Remove(overlay);
                storyboard.Begin();
            }
            catch (Exception ex)
            {
                Logger.LogError("CloseSlidingPanelFor failed", ex);
            }
        }

        /// <summary>
        /// Opens the GameBanana login as a slide-out panel, reusing the same panel host as the
        /// mod detail and browser panels.
        /// </summary>
        /// <returns>Captured cookie header, or null when the user cancelled.</returns>
        // One WebView session for both the login and the Cloudflare challenge. Re-creating the
        // control on every attempt dropped session-only cookies (the login cookie has no
        // expiry), so the next panel always opened logged out and comments stayed locked.
        private Controls.WebViewOverlay? _sharedWebViewOverlay;

        private Controls.WebViewOverlay GetSharedWebViewOverlay()
            => _sharedWebViewOverlay ??= new Controls.WebViewOverlay();

        public async Task<(string? Cookies, string? UserAgent, bool DontAskAgain)> ShowLoginPanelAsync(
            string url,
            string title = "GameBanana Login")
        {
            var overlay = GetSharedWebViewOverlay();
            ShowSlidingPanel(overlay, title);

            try
            {
                var cookies = await overlay.ShowAsync(url, title);
                // The User-Agent must travel with the cookies: GameBanana binds the session
                // to it, and a mismatch leaves every later request logged out.
                return (cookies, overlay.UserAgent, overlay.DontAskAgain);
            }
            finally
            {
                // Hide the panel but keep the WebView session alive for the next login or
                // Cloudflare challenge. It is released with the main window.
                CloseSlidingPanelFor(overlay);
            }
        }

        /// <summary>
        /// Opens the same WebView panel used for the GameBanana login, but for the Cloudflare
        /// challenge. Returns the cookie header and the User-Agent it was issued for - the
        /// clearance cookie is only valid with that exact User-Agent.
        /// </summary>
        public async Task<(string? Cookies, string? UserAgent)> ShowCloudflareBypassPanelAsync()
        {
            // Same persistent session as the login panel.
            var overlay = GetSharedWebViewOverlay();
            ShowSlidingPanel(overlay, "Cloudflare");

            try
            {
                var cookies = await overlay.ShowAsync(
                    "https://gamebanana.com",
                    "Cloudflare",
                    showDontAskAgain: false);

                return (cookies, overlay.UserAgent);
            }
            finally
            {
                CloseSlidingPanelFor(overlay);
            }
        }

        /// <summary>
        /// Opens an arbitrary GameBanana page (e.g. an author profile) in the same shared
        /// mini-browser, so the existing GameBanana session/cookies apply.
        /// </summary>
        public async Task ShowBrowserPanelAsync(string url, string title)
        {
            var overlay = GetSharedWebViewOverlay();
            ShowSlidingPanel(overlay, title);

            try
            {
                await overlay.ShowAsync(
                    url,
                    title,
                    showDontAskAgain: false,
                    showSessionActions: false);
            }
            finally
            {
                CloseSlidingPanelFor(overlay);
            }
        }

        private void ShowSlidingPanel(UserControl userControl, string title)
        {
            try
            {
                // Check if panel of this type is already open
                var existingPanel = _openPanelOverlays
                    .SelectMany(o => FindUserControlsInOverlay<UserControl>(o))
                    .FirstOrDefault(uc => uc.GetType() == userControl.GetType());
                
                if (existingPanel != null)
                {
                    // Special case: if a GB browser is already open and the new one has a pending URL,
                    // navigate to that URL in the existing browser instead of blocking.
                    if (existingPanel is Pages.GameBananaBrowserUserControl existingBrowser &&
                        userControl is Pages.GameBananaBrowserUserControl newBrowser &&
                        newBrowser._pendingModUrl != null)
                    {
                        var url = newBrowser._pendingModUrl;
                        newBrowser._pendingModUrl = null;
                        Logger.LogInfo($"[ShowSlidingPanel] GB browser already open — routing URL to existing browser: {url}");
                        _ = existingBrowser.LoadModDetailsFromUrlAsync(url);
                        return;
                    }

                    Logger.LogInfo($"[ShowSlidingPanel] Panel of type {userControl.GetType().Name} is already open, skipping");
                    return;
                }
                Logger.LogInfo($"[ShowSlidingPanel] Opening new panel: {userControl.GetType().Name}");

                // The login/Cloudflare overlay is a shared instance. Its previous host can
                // still be its visual parent when the close animation did not complete, and
                // adding a parented control throws (WinUI reports it as a missing component).
                if (userControl.Parent is Panel staleParent)
                {
                    staleParent.Children.Remove(userControl);
                }
                else if (userControl.Parent is ContentControl staleContent)
                {
                    staleContent.Content = null;
                }

                // Create transparent overlay - only for panel area, not covering menu
                var overlay = new Grid
                {
                    Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    Margin = new Thickness(320, TitleBarHeight, 0, 0) // Start after the menu (320px) and below the title bar
                };

                // No size restrictions - UserControls will auto-size
                
                // Create panel sliding from right - full height, width to fill remaining space
                var dialogContainer = new Border
                {
                    CornerRadius = new CornerRadius(8, 0, 0, 0), // Rounded only on top-left, like the content layer
                    HorizontalAlignment = HorizontalAlignment.Stretch, // All panels stretch to full width
                    VerticalAlignment = VerticalAlignment.Stretch,
                    Margin = new Thickness(0, 0, 0, 0), // No margin needed since overlay already starts after menu
                    BorderThickness = new Thickness(1, 1, 0, 0) // Left and top edge, like the content layer
                };
                ApplyPanelChrome(dialogContainer);
                // Theme switches (including Auto following the system) re-tint the panel
                dialogContainer.ActualThemeChanged += (sender, _) => ApplyPanelChrome((Border)sender);

                // Create main grid for content - fill entire container
                var mainGrid = new Grid
                {
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch
                };
                
                // Set UserControl to fill available space completely
                userControl.HorizontalAlignment = HorizontalAlignment.Stretch;
                userControl.VerticalAlignment = VerticalAlignment.Stretch;
                userControl.Margin = new Thickness(12); // Smaller margins for more space
                
                // Set sizing for all controls
                userControl.Width = double.NaN; // Auto width - fill available space
                userControl.Height = double.NaN; // Auto height - fill container

                mainGrid.Children.Add(userControl);
                dialogContainer.Child = mainGrid;
                overlay.Children.Add(dialogContainer);

                // Add slide-in animation from right
                var slideTransform = new Microsoft.UI.Xaml.Media.TranslateTransform();
                dialogContainer.RenderTransform = slideTransform;
                
                // Start off-screen to the right
                slideTransform.X = 800;
                
                // Function to start animation
                Action startAnimation = () =>
                {
                    // Animate sliding in
                    var duration = new Duration(TimeSpan.FromMilliseconds(300));
                    
                    var slideAnimation = new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation
                    {
                        From = 800,
                        To = 0,
                        Duration = duration,
                        EasingFunction = new Microsoft.UI.Xaml.Media.Animation.CubicEase { EasingMode = Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseOut }
                    };
                    
                    Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(slideAnimation, slideTransform);
                    Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(slideAnimation, "X");
                    
                    var storyboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
                    storyboard.Children.Add(slideAnimation);
                    storyboard.Begin();
                };

                // Start animation immediately for all controls
                startAnimation();

                // Add overlay to parent grid for fullscreen effect
                Grid? parentGrid = null;
                
                // Try to find the Frame's parent grid (fullscreen but not affecting menu)
                var current = this.Content as FrameworkElement; // this.Content is NavigationView
                while (current != null && !(current is Grid))
                {
                    current = current.Parent as FrameworkElement;
                }
                parentGrid = current as Grid; // This should be MainRoot

                if (parentGrid != null)
                {
                    // Add overlay to tracking list
                    _openPanelOverlays.Add(overlay);
                    
                    // Disable game selection while any panel is open
                    if (GameSelectionComboBox != null)
                        GameSelectionComboBox.IsEnabled = false;
                    
                    parentGrid.Children.Add(overlay);

                    // Track GameBanana browser for reload on close
                    var gameBananaBrowser = userControl as Pages.GameBananaBrowserUserControl;

                    // Function to close with slide-out animation
                    Func<Task> closeWithAnimationAsync = async () =>
                    {
                        // Remove from tracking list
                        _openPanelOverlays.Remove(overlay);

                        // Re-enable game selection if no more panels are open
                        if (_openPanelOverlays.Count == 0 && GameSelectionComboBox != null)
                            GameSelectionComboBox.IsEnabled = true;
                        
                        // Create slide-out animation
                        var duration = new Duration(TimeSpan.FromMilliseconds(250));
                        
                        var slideOutAnimation = new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation
                        {
                            From = 0,
                            To = dialogContainer.ActualWidth > 0 ? dialogContainer.ActualWidth : 800,
                            Duration = duration,
                            EasingFunction = new Microsoft.UI.Xaml.Media.Animation.CubicEase { EasingMode = Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseIn }
                        };
                        
                        Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(slideOutAnimation, slideTransform);
                        Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(slideOutAnimation, "X");
                        
                        var slideOutStoryboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
                        slideOutStoryboard.Children.Add(slideOutAnimation);
                        
                        // Remove overlay when animation completes
                        slideOutStoryboard.Completed += (s, e) => 
                        {
                            parentGrid.Children.Remove(overlay);
                            
                            // Restore menu regeneration when settings panel is closed
                            if (userControl is SettingsUserControl && App.Current is App app && app.MainWindow is MainWindow mainWindow)
                            {
                                mainWindow._suppressMenuRegeneration = false;
                            }
                        };
                        slideOutStoryboard.Begin();
                        
                        // Wait for animation to complete
                        await Task.Delay((int)duration.TimeSpan.TotalMilliseconds + 50);
                    };
                    
                    // Synchronous wrapper for simple close handlers
                    Action closeWithAnimation = () => _ = closeWithAnimationAsync();

                    // Handle CloseRequested event from UserControl
                    if (userControl is SettingsUserControl settingsControl)
                    {
                        settingsControl.CloseRequested += async (s, args) => 
                        {
                            try
                            {
                                await closeWithAnimationAsync();

                                // Regenerate menu if category management changed
                                if (args.CategoryManagementChanged)
                                {
                                    await GenerateModCharacterMenuAsync();
                                    Logger.LogInfo("Regenerated menu after category management changes");
                                }
                            }
                            catch (System.OperationCanceledException)
                            {
                                Logger.LogDebug("MainWindow.ShowSlidingPanel failed: canceled");
                            }
                            catch (System.Exception ex)
                            {
                                Logger.LogError("MainWindow.ShowSlidingPanel failed", ex);
                            }
                        };
                    }
                    else if (userControl is PresetsUserControl presetsControl)
                    {
                        presetsControl.CloseRequested += (s, args) => closeWithAnimation();
                    }
                    else if (gameBananaBrowser != null)
                    {
                        gameBananaBrowser.CloseRequested += async (s, args) => 
                        {
                            try
                            {
                                await closeWithAnimationAsync();

                                // The installed mod was added to the cached list and the
                                // current view was refreshed incrementally in OnModInstalled.
                                if (args.ModWasInstalled)
                                {
                                    RefreshGameBananaBrowserInstallationStatus();
                                    Logger.LogInfo("GameBanana install completed; used incremental grid refresh");
                                }
                            }
                            catch (System.OperationCanceledException)
                            {
                                Logger.LogDebug("MainWindow.ShowSlidingPanel failed: canceled");
                            }
                            catch (System.Exception ex)
                            {
                                Logger.LogError("MainWindow.ShowSlidingPanel failed", ex);
                            }
                        };
                    }
                    else if (userControl is ModDetailUserControl modDetailControl)
                    {
                        modDetailControl.CloseRequested += (s, args) =>
                        {
                            closeWithAnimation();
                            RestoreSearchFilterIfNeeded();
                        };
                    }
                    else if (userControl is Controls.ImageCropInspectionPanel cropPanel)
                    {
                        cropPanel.CloseRequested += (s, args) => closeWithAnimation();
                    }
                    else if (userControl is Controls.MinitileSourceSelectionPanel minitilePanel)
                    {
                        minitilePanel.CloseRequested += (s, args) => closeWithAnimation();
                    }
                    else if (userControl is ImagePreviewUserControl imagePreviewControl)
                    {
                        imagePreviewControl.CloseRequested += (s, args) => closeWithAnimation();
                    }
                    
                    // Escape key handler - close ALL panels
                    overlay.KeyDown += async (s, args) =>
                    {
                        try
                        {
                            if (args.Key == Windows.System.VirtualKey.Escape)
                            {
                                args.Handled = true;
                                await HandleEscapeClosePanelsAsync();
                            }
                        }
                        catch (System.OperationCanceledException)
                        {
                            Logger.LogDebug("MainWindow.ShowSlidingPanel failed: canceled");
                        }
                        catch (System.Exception ex)
                        {
                            Logger.LogError("MainWindow.ShowSlidingPanel failed", ex);
                        }
                    };

                    // Make overlay focusable to receive key events
                    overlay.IsTabStop = true;
                    overlay.AllowFocusOnInteraction = true;
                    overlay.Focus(FocusState.Programmatic);
                }
            }
            catch (Exception ex)
            {
                Logger.LogError($"Failed to show sliding panel for {title}", ex);
            }
        }

        /// <summary>
        /// Close all open sliding panels
        /// </summary>
        private async Task<bool> HandleEscapeClosePanelsAsync()
        {
            if (_openPanelOverlays.Count == 0)
                return false;

            try
            {
                // Check before closing - _openPanelOverlays is cleared inside CloseAllPanelsAsync
                var modWasInstalled = _openPanelOverlays
                    .SelectMany(o => FindUserControlsInOverlay<Pages.GameBananaBrowserUserControl>(o))
                    .Any(gb => gb._modWasInstalled);

                await CloseAllPanelsAsync();
                RestoreSearchFilterIfNeeded();

                if (modWasInstalled)
                {
                    RefreshGameBananaBrowserInstallationStatus();
                    Logger.LogInfo("GameBanana install completed; used incremental grid refresh");
                }
                return true;
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("MainWindow.HandleEscapeClosePanelsAsync failed: canceled");
                return false;
            }
            catch (System.Exception ex)
            {
                Logger.LogError("MainWindow.HandleEscapeClosePanelsAsync failed", ex);
                return false;
            }
        }

        /// <summary>
        /// True when keyboard focus is inside a ContentDialog, Flyout, ComboBox dropdown or
        /// another popup. Escape must be handled by that popup first instead of closing the
        /// sliding panel underneath it.
        /// </summary>
        private bool IsKeyboardFocusInPopup()
        {
            try
            {
                var xamlRoot = Content?.XamlRoot;
                if (xamlRoot == null)
                    return false;

                var focused = FocusManager.GetFocusedElement(xamlRoot) as DependencyObject;
                while (focused != null)
                {
                    if (focused is Popup || focused is ContentDialog || focused is FlyoutPresenter)
                        return true;

                    var typeName = focused.GetType().Name;
                    if (typeName.Contains("PopupRoot", StringComparison.Ordinal) ||
                        typeName.Contains("FlyoutPresenter", StringComparison.Ordinal) ||
                        typeName.Contains("ContentDialog", StringComparison.Ordinal))
                        return true;

                    focused = VisualTreeHelper.GetParent(focused);
                }
            }
            catch
            {
                // Focus inspection is best-effort; fall through and let the panel close.
            }
            return false;
        }

        private async Task CloseAllPanelsAsync()
        {
            try
            {
                // Get parent grid
                Grid? parentGrid = null;
                var current = this.Content as FrameworkElement;
                while (current != null && !(current is Grid))
                {
                    current = current.Parent as FrameworkElement;
                }
                parentGrid = current as Grid;

                if (parentGrid != null && _openPanelOverlays.Count > 0)
                {
                    // Create list of overlays to close (copy to avoid modification during iteration)
                    var overlaysToClose = _openPanelOverlays.ToList();
                    
                    // Clear the tracking list
                    _openPanelOverlays.Clear();

                    // Re-enable game selection
                    if (GameSelectionComboBox != null)
                        GameSelectionComboBox.IsEnabled = true;
                    
                    // Close all panels with animation
                    var closeTasks = new List<Task>();
                    
                    foreach (var overlay in overlaysToClose)
                    {
                        if (parentGrid.Children.Contains(overlay))
                        {
                            closeTasks.Add(CloseOverlayWithAnimationAsync(overlay, parentGrid));
                        }
                    }
                    
                    // Wait for all animations to complete
                    await Task.WhenAll(closeTasks);
                    
                    Logger.LogInfo($"Closed {overlaysToClose.Count} sliding panels");
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to close all panels", ex);
            }
        }

        /// <summary>
        /// Close a specific overlay with slide-out animation
        /// </summary>
        private async Task CloseOverlayWithAnimationAsync(Grid overlay, Grid parentGrid)
        {
            try
            {
                // Find the dialog container (Border) in the overlay
                var dialogContainer = overlay.Children.OfType<Border>().FirstOrDefault();
                if (dialogContainer?.RenderTransform is Microsoft.UI.Xaml.Media.TranslateTransform slideTransform)
                {
                    // Create slide-out animation
                    var duration = new Duration(TimeSpan.FromMilliseconds(250));
                    
                    var slideOutAnimation = new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation
                    {
                        From = 0,
                        To = dialogContainer.ActualWidth > 0 ? dialogContainer.ActualWidth : 800,
                        Duration = duration,
                        EasingFunction = new Microsoft.UI.Xaml.Media.Animation.CubicEase { EasingMode = Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseIn }
                    };
                    
                    Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(slideOutAnimation, slideTransform);
                    Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(slideOutAnimation, "X");
                    
                    var slideOutStoryboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
                    slideOutStoryboard.Children.Add(slideOutAnimation);
                    
                    // Remove overlay when animation completes
                    slideOutStoryboard.Completed += (s, e) => 
                    {
                        if (parentGrid.Children.Contains(overlay))
                        {
                            parentGrid.Children.Remove(overlay);
                        }
                    };
                    
                    slideOutStoryboard.Begin();
                    
                    // Wait for animation to complete
                    await Task.Delay((int)duration.TimeSpan.TotalMilliseconds + 50);
                }
                else
                {
                    // Fallback: remove immediately if no animation transform found
                    if (parentGrid.Children.Contains(overlay))
                    {
                        parentGrid.Children.Remove(overlay);
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to close overlay with animation", ex);
                // Fallback: remove immediately
                if (parentGrid.Children.Contains(overlay))
                {
                    parentGrid.Children.Remove(overlay);
                }
            }
        }

        /// <summary>
        /// Find UserControls of specific type in an overlay
        /// </summary>
        private IEnumerable<T> FindUserControlsInOverlay<T>(Grid overlay) where T : UserControl
        {
            var results = new List<T>();
            
            try
            {
                // Search through the overlay's children
                foreach (var child in overlay.Children)
                {
                    if (child is T directMatch)
                    {
                        results.Add(directMatch);
                    }
                    else if (child is Border border && border.Child is Grid grid)
                    {
                        // Look in the main grid of the dialog container
                        foreach (var gridChild in grid.Children)
                        {
                            if (gridChild is T match)
                            {
                                results.Add(match);
                            }
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError($"Failed to find UserControls of type {typeof(T).Name} in overlay", ex);
            }
            
            return results;
        }
        
        /// <summary>
        /// Refreshes installation status in all open GameBanana browser instances
        /// </summary>
        public void RefreshGameBananaBrowserInstallationStatus()
        {
            try
            {
                var gameBananaBrowsers = _openPanelOverlays
                    .SelectMany(o => FindUserControlsInOverlay<Pages.GameBananaBrowserUserControl>(o))
                    .ToList();
                
                if (gameBananaBrowsers.Any())
                {
                    foreach (var browser in gameBananaBrowsers)
                    {
                        browser.RefreshModInstallationStatus();
                    }
                    Logger.LogInfo($"Refreshed installation status for {gameBananaBrowsers.Count} GameBanana browser(s)");
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to refresh GameBanana browser installation status", ex);
            }
        }
    }
}
