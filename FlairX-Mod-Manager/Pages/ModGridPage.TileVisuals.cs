using Microsoft.UI.Xaml;

namespace FlairX_Mod_Manager.Pages
{
    /// <summary>
    /// Visual helpers for mod/category tiles.
    /// </summary>
    public sealed partial class ModGridPage
    {
        /// <summary>Keeps the artwork, hover zoom and overlays inside the rounded card.</summary>
        private void TileClipHost_SizeChanged(object sender, SizeChangedEventArgs e)
            => TileClipHelper.ApplyRoundedClip(sender, e);
    }
}
