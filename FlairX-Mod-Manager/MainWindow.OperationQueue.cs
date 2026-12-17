using System;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Windowing;

namespace FlairX_Mod_Manager
{
    public sealed partial class MainWindow
    {
        private bool _operationQueueHooked;

        private void InitializeOperationQueue()
        {
            OperationQueue.Initialize(DispatcherQueue);
            if (!_operationQueueHooked)
            {
                OperationQueue.Changed += (_, _) => UpdateOperationQueueButtonState();
                OperationQueueFlyout.Opening += (_, _) => UpdateOperationQueueFlyoutSize();
                _operationQueueHooked = true;
            }
            UpdateOperationQueueUi();
        }

        private void UpdateOperationQueueFlyoutSize()
        {
            try
            {
                var displayArea = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary);
                var scale = (Content as FrameworkElement)?.XamlRoot?.RasterizationScale ?? 1;
                if (scale <= 0) scale = 1;
                OperationQueuePanel.ApplySizeConstraints(displayArea.WorkArea.Height / scale);
            }
            catch (Exception ex)
            {
                Logger.LogDebug($"Could not determine queue flyout size: {ex.Message}");
            }
        }

        /// <summary>Refreshes the title-bar queue button labels and state.</summary>
        public void UpdateOperationQueueUi()
        {
            OperationQueueButton.Visibility = Visibility.Visible;

            var lang = _lang.Count > 0 ? _lang : SharedUtilities.LoadLanguageDictionary();
            var title = SharedUtilities.GetTranslation(lang, "Queue_Title");
            ToolTipService.SetToolTip(OperationQueueButton, title);
            AutomationProperties.SetName(OperationQueueButton, title);
            UpdateOperationQueueButtonState();
        }

        private void UpdateOperationQueueButtonState()
        {
            if (!DispatcherQueue.HasThreadAccess)
            {
                DispatcherQueue.TryEnqueue(UpdateOperationQueueButtonState);
                return;
            }

            int count = OperationQueue.ActiveAndQueuedCount;
            OperationQueueBadge.Visibility = count > 0 ? Visibility.Visible : Visibility.Collapsed;
            OperationQueueBadgeText.Text = count > 99 ? "99+" : count.ToString();

            var active = OperationQueue.ActiveOperation;
            OperationQueueButtonProgress.Visibility = active != null ? Visibility.Visible : Visibility.Collapsed;
            if (active != null)
            {
                OperationQueueButtonProgress.IsIndeterminate = active.IsIndeterminate;
                OperationQueueButtonProgress.Value = active.Progress;
            }
            else
            {
                OperationQueueButtonProgress.IsIndeterminate = false;
                OperationQueueButtonProgress.Value = 0;
            }
        }

        private void StartHotkeyScan(string context)
        {
            _ = Task.Run(async () =>
            {
                try
                {
                    Logger.LogInfo($"Starting full hotkey detection {context}");
                    await Pages.HotkeyFinderPage.RefreshAllModsHotkeysStaticAsync();
                    Logger.LogInfo($"Completed full hotkey detection {context}");
                }
                catch (Exception ex)
                {
                    Logger.LogError("Failed to auto-detect hotkeys", ex);
                }
            });
        }
    }
}
