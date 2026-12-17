using Microsoft.UI.Xaml;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class GameBananaBrowserUserControl
    {
        /// <summary>Keeps the artwork and hover zoom inside the rounded card (same as the mod grid).</summary>
        private void TileClipHost_SizeChanged(object sender, SizeChangedEventArgs e)
            => TileClipHelper.ApplyRoundedClip(sender, e);
    }
}
