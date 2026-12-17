using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Threading.Tasks;

namespace FlairX_Mod_Manager.Dialogs
{
    public partial class GameBananaFileExtractionDialog
    {
        private async void OnPrimaryButtonClick(ContentDialog sender, ContentDialogButtonClickEventArgs args)
        {
            try
            {
                // In preview-only mode (empty file list), the primary button is Cancel.
                if (_selectedFiles.Count == 0)
                {
                    Hide();
                    return;
                }

                // Keep the dialog open while the queue entry is being prepared.
                args.Cancel = true;

                if (string.IsNullOrWhiteSpace(_categoryComboBox.Text.Trim()) ||
                    IsReservedWindowsName(_categoryComboBox.Text.Trim()) ||
                    IsReservedWindowsName(_modNameTextBox.Text.Trim()))
                {
                    return;
                }

                IsPrimaryButtonEnabled = false;
                IsSecondaryButtonEnabled = false;
                await QueueInstallFromDialogAsync();
            }
            catch (OperationCanceledException)
            {
                Logger.LogDebug("GameBananaFileExtractionDialog.OnPrimaryButtonClick failed: canceled");
            }
            catch (Exception ex)
            {
                Logger.LogError("GameBananaFileExtractionDialog.OnPrimaryButtonClick failed", ex);
                IsPrimaryButtonEnabled = true;
                IsSecondaryButtonEnabled = true;
            }
        }

        private async void OnSecondaryButtonClick(ContentDialog sender, ContentDialogButtonClickEventArgs args)
        {
            try
            {
                args.Cancel = true;
                IsPrimaryButtonEnabled = false;
                IsSecondaryButtonEnabled = false;
                await QueuePreviewOnlyFromDialogAsync();
            }
            catch (OperationCanceledException)
            {
                Logger.LogDebug("GameBananaFileExtractionDialog.OnSecondaryButtonClick failed: canceled");
            }
            catch (Exception ex)
            {
                Logger.LogError("GameBananaFileExtractionDialog.OnSecondaryButtonClick failed", ex);
                IsPrimaryButtonEnabled = true;
                IsSecondaryButtonEnabled = true;
            }
        }
    }
}
