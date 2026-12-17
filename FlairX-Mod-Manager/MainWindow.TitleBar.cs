using System;
using System.Collections.Generic;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace FlairX_Mod_Manager
{
    /// <summary>
    /// Custom Windows 11 title bar: app icon + name on the left, the global search box in the middle.
    /// The whole AppTitleBar is a drag region; the search box is registered as a passthrough region
    /// so it stays clickable.
    /// </summary>
    public sealed partial class MainWindow
    {
        /// <summary>Height of the custom title bar row in MainWindow.xaml (DIPs).</summary>
        internal const double TitleBarHeight = 48;

        /// <summary>
        /// Looks up an application resource (including Fluent theme resources from XamlControlsResources).
        /// Uses the indexer, which searches merged and theme dictionaries; returns null when the key is missing.
        /// </summary>
        internal static T? GetAppResource<T>(string key) where T : class
        {
            try
            {
                return Application.Current.Resources[key] as T;
            }
            catch
            {
                return null;
            }
        }

        private void InitializeTitleBar()
        {
            try
            {
                ExtendsContentIntoTitleBar = true;
                SetTitleBar(AppTitleBar);

                if (AppWindowTitleBar.IsCustomizationSupported())
                {
                    // 48 px caption buttons to match the title bar height
                    AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;
                }

                AppTitleBar.Loaded += (_, _) => UpdateTitleBarRegions();
                AppTitleBar.SizeChanged += (_, _) => UpdateTitleBarRegions();
                TitleBarSearchHost.SizeChanged += (_, _) => UpdateTitleBarRegions();
                AppTitleBar.Loaded += (_, _) =>
                {
                    if (AppTitleBar.XamlRoot != null)
                        AppTitleBar.XamlRoot.Changed += (_, _) => UpdateTitleBarRegions();
                };

                // Dim the title when the window is inactive, like system title bars do
                Activated += (_, args) =>
                {
                    if (AppTitleBarText == null) return;
                    var key = args.WindowActivationState == WindowActivationState.Deactivated
                        ? "TextFillColorTertiaryBrush"
                        : "TextFillColorPrimaryBrush";
                    if (GetAppResource<Brush>(key) is Brush b)
                        AppTitleBarText.Foreground = b;
                };
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to initialize custom title bar", ex);
            }
        }

        private void UpdateTitleBarRegions()
        {
            try
            {
                if (AppTitleBar?.XamlRoot == null || AppWindow == null)
                    return;

                double scale = AppTitleBar.XamlRoot.RasterizationScale;
                if (scale <= 0) scale = 1.0;

                // Keep content clear of the minimize/maximize/close buttons
                TitleBarRightInset.Width = new GridLength(Math.Max(0, AppWindow.TitleBar.RightInset / scale));

                var passthrough = new List<Windows.Graphics.RectInt32>();
                if (TitleBarSearchHost != null &&
                    TitleBarSearchHost.Visibility == Visibility.Visible &&
                    TitleBarSearchHost.ActualWidth > 0 &&
                    TitleBarSearchHost.ActualHeight > 0)
                {
                    var bounds = TitleBarSearchHost.TransformToVisual(null).TransformBounds(
                        new Windows.Foundation.Rect(0, 0, TitleBarSearchHost.ActualWidth, TitleBarSearchHost.ActualHeight));

                    passthrough.Add(new Windows.Graphics.RectInt32(
                        (int)Math.Round(bounds.X * scale),
                        (int)Math.Round(bounds.Y * scale),
                        (int)Math.Round(bounds.Width * scale),
                        (int)Math.Round(bounds.Height * scale)));
                }

                InputNonClientPointerSource
                    .GetForWindowId(AppWindow.Id)
                    .SetRegionRects(NonClientRegionKind.Passthrough, passthrough.ToArray());
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to update title bar regions", ex);
            }
        }
    }
}
