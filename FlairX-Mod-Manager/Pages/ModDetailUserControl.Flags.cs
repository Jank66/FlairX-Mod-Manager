using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace FlairX_Mod_Manager.Pages
{
    /// <summary>
    /// The mod flags (StatusKeeper sync, NSFW, broken) are toggle switches like every other
    /// on/off setting in the app. They forward to the existing Checked/Unchecked handlers.
    /// </summary>
    public sealed partial class ModDetailUserControl
    {
        private void ModStatusKeeperSyncCheckBox_Toggled(object sender, RoutedEventArgs e)
        {
            UpdateFlagToggleLabels();
            if (ModStatusKeeperSyncCheckBox.IsOn) ModStatusKeeperSyncCheckBox_Checked(sender, e);
            else ModStatusKeeperSyncCheckBox_Unchecked(sender, e);
        }

        private void ModNSFWCheckBox_Toggled(object sender, RoutedEventArgs e)
        {
            UpdateFlagToggleLabels();
            if (ModNSFWCheckBox.IsOn) ModNSFWCheckBox_Checked(sender, e);
            else ModNSFWCheckBox_Unchecked(sender, e);
        }

        private void ModBrokenCheckBox_Toggled(object sender, RoutedEventArgs e)
        {
            UpdateFlagToggleLabels();
            if (ModBrokenCheckBox.IsOn) ModBrokenCheckBox_Checked(sender, e);
            else ModBrokenCheckBox_Unchecked(sender, e);
        }

        private void UpdateFlagToggleLabels()
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var onText = SharedUtilities.GetTranslation(lang, "ToggleSwitch_On");
            var offText = SharedUtilities.GetTranslation(lang, "ToggleSwitch_Off");
            SetFlagLabel(ModStatusKeeperSyncCheckBoxToggleLabel, ModStatusKeeperSyncCheckBox, onText, offText);
            SetFlagLabel(ModNSFWCheckBoxToggleLabel, ModNSFWCheckBox, onText, offText);
            SetFlagLabel(ModBrokenCheckBoxToggleLabel, ModBrokenCheckBox, onText, offText);
        }

        private static void SetFlagLabel(TextBlock? label, ToggleSwitch? toggle, string onText, string offText)
        {
            if (label != null && toggle != null)
                label.Text = toggle.IsOn ? onText : offText;
        }
    }
}
