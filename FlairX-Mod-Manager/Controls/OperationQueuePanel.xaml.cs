using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using FlairX_Mod_Manager.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Windowing;

namespace FlairX_Mod_Manager.Controls
{
    public sealed partial class OperationQueuePanel : UserControl
    {
        private bool _subscribed;
        private Dictionary<string, string> _lang = new();

        public OperationQueuePanel()
        {
            InitializeComponent();

            ActiveList.ItemsSource = OperationQueue.Active;
            PendingList.ItemsSource = OperationQueue.PendingItems;
            HistoryList.ItemsSource = OperationQueue.History;
            FailedList.ItemsSource = OperationQueue.Failed;

            Loaded += (_, _) =>
            {
                LoadLanguage();
                Subscribe();
                ApplySizeConstraints();
                RefreshView();
            };
            Unloaded += (_, _) => Unsubscribe();
        }

        private void Subscribe()
        {
            if (_subscribed) return;
            OperationQueue.Changed += OnQueueChanged;
            _subscribed = true;
        }

        private void Unsubscribe()
        {
            if (!_subscribed) return;
            OperationQueue.Changed -= OnQueueChanged;
            _subscribed = false;
        }

        private void OnQueueChanged(object? sender, EventArgs e)
        {
            if (DispatcherQueue.HasThreadAccess)
                RefreshView();
            else
                DispatcherQueue.TryEnqueue(RefreshView);
        }

        private string T(string key)
            => SharedUtilities.GetTranslation(_lang, key);

        private void LoadLanguage()
        {
            _lang = SharedUtilities.LoadLanguageDictionary();
            QueueTitleText.Text = T("Queue_Title");
            ActiveHeaderText.Text = T("Queue_Active");
            PendingHeaderText.Text = T("Queue_Pending");
            HistoryHeaderText.Text = T("Queue_History");
            FailedHeaderText.Text = T("Queue_Failed");
            EmptyText.Text = T("Queue_Empty");
            ClearFinishedButton.Content = T("Queue_Clear");
        }

        internal void ApplySizeConstraints(double? screenHeightDips = null)
        {
            try
            {
                var scale = XamlRoot?.RasterizationScale ?? 1;
                if (scale <= 0) scale = 1;
                var screenHeight = screenHeightDips ?? DisplayArea.Primary.WorkArea.Height / scale;
                var halfScreen = Math.Max(320, screenHeight * 0.5);

                QueueRootGrid.MaxHeight = halfScreen;
                // Leave room for the header and padding; the list itself scrolls vertically.
                QueueScrollViewer.MaxHeight = Math.Max(220, halfScreen - 64);
            }
            catch
            {
                QueueRootGrid.MaxHeight = 540;
                QueueScrollViewer.MaxHeight = 476;
            }
        }

        private void RefreshView()
        {
            if (!_subscribed) return;

            ActiveSection.Visibility = OperationQueue.Active.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            PendingSection.Visibility = OperationQueue.Pending.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            HistorySection.Visibility = OperationQueue.History.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            FailedSection.Visibility = OperationQueue.Failed.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            ActiveHeaderText.Text = $"{T("Queue_Active")} ({OperationQueue.Active.Count})";
            PendingHeaderText.Text = $"{T("Queue_Pending")} ({OperationQueue.Pending.Count})";
            HistoryHeaderText.Text = $"{T("Queue_History")} ({OperationQueue.History.Count})";
            FailedHeaderText.Text = $"{T("Queue_Failed")} ({OperationQueue.Failed.Count})";
            EmptyState.Visibility = OperationQueue.Active.Count == 0 &&
                                    OperationQueue.Pending.Count == 0 &&
                                    OperationQueue.History.Count == 0 &&
                                    OperationQueue.Failed.Count == 0
                ? Visibility.Visible
                : Visibility.Collapsed;
            ClearFinishedButton.IsEnabled = OperationQueue.History.Count > 0 || OperationQueue.Failed.Count > 0;
        }

        private async void CancelActive_Click(object sender, RoutedEventArgs e)
        {
            if (sender is not Button { Tag: QueueOperationItem item } || !item.CanCancel)
                return;

            var dialog = new ContentDialog
            {
                XamlRoot = XamlRoot,
                Title = T("Queue_CancelConfirmTitle"),
                Content = string.Format(
                    T("Queue_CancelConfirmMessage"),
                    item.Title),
                PrimaryButtonText = T("Queue_Cancel"),
                CloseButtonText = T("Queue_KeepRunning"),
                DefaultButton = ContentDialogButton.Close
            };

            var result = await FlairX_Mod_Manager.MainWindow.ShowDialogAsync(dialog);
            if (result == ContentDialogResult.Primary && item.State == OperationState.Running && item.CanCancel)
                OperationQueue.Cancel(item);
        }

        private void PendingMoveUp_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button { Tag: QueueOperationItem item })
                OperationQueue.MovePending(item, -1);
        }

        private void PendingMoveDown_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button { Tag: QueueOperationItem item })
                OperationQueue.MovePending(item, 1);
        }

        private void RemoveItem_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button { Tag: QueueOperationItem item })
                OperationQueue.Remove(item);
        }

        private void RetryItem_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button { Tag: QueueOperationItem item })
                OperationQueue.Retry(item);
        }

        private void ClearFinished_Click(object sender, RoutedEventArgs e)
        {
            OperationQueue.ClearFinished();
        }

        private void PendingList_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
        {
            var order = PendingList.Items.OfType<QueueOperationItem>().ToList();
            OperationQueue.ApplyPendingOrder(order);
        }
    }
}
