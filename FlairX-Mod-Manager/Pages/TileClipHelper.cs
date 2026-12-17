using System;
using System.Numerics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Hosting;

namespace FlairX_Mod_Manager.Pages
{
    /// <summary>
    /// Rounded clipping for image tiles. XAML CornerRadius on a Border does not clip a scaled Image
    /// (hover zoom) or acrylic; a geometric clip on the element's composition visual does,
    /// including render transforms of its children.
    /// </summary>
    internal static class TileClipHelper
    {
        /// <summary>Must match FxCardCornerRadius in App.xaml.</summary>
        public const float TileCornerRadius = 8f;

        public static void ApplyRoundedClip(object sender, SizeChangedEventArgs e)
        {
            if (sender is not FrameworkElement host || e.NewSize.Width <= 0 || e.NewSize.Height <= 0)
                return;

            try
            {
                var visual = ElementCompositionPreview.GetElementVisual(host);
                var compositor = visual.Compositor;

                var geometry = compositor.CreateRoundedRectangleGeometry();
                geometry.Size = new Vector2((float)e.NewSize.Width, (float)e.NewSize.Height);
                geometry.CornerRadius = new Vector2(TileCornerRadius, TileCornerRadius);

                visual.Clip = compositor.CreateGeometricClip(geometry);
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to apply rounded clip to tile", ex);
            }
        }
    }
}
