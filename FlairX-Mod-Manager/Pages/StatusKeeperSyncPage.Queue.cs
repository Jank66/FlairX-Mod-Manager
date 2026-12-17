using System.Collections.Generic;
using System.Linq;
using FlairX_Mod_Manager.Services;

namespace FlairX_Mod_Manager.Pages
{
    public sealed partial class StatusKeeperSyncPage
    {
        private static void QueueAutomaticStatusSync()
        {
            if (App.Current is App app && app.MainWindow is MainWindow mw)
            {
                mw.DispatcherQueue.TryEnqueue(() =>
                {
                    if (OperationQueue.ActiveOperation?.Tag == "statuskeeper-sync" ||
                        OperationQueue.Pending.Any(item => item.Tag == "statuskeeper-sync"))
                        return;

                    var lang = SharedUtilities.LoadLanguageDictionary("StatusKeeper");
                    var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_DynamicSync_Label");
                    var description = SharedUtilities.GetTranslation(lang, "StatusKeeper_Syncing");
                    OperationQueue.Enqueue(title, description, async context =>
                    {
                        context.SetCanCancel(false);
                        var result = await SyncPersistentVariables();
                        if (result.updateCount > 0 || result.lodSyncCount > 0)
                            LogStatic(BuildSyncMessage("Queue_StatusKeeper_AutoComplete",
                                result.updateCount, result.fileCount, result.lodSyncCount));
                    }, "statuskeeper-sync", recordHistory: false);
                });
                return;
            }

            _ = SyncPersistentVariables();
        }

        private void EnqueueManualStatusKeeperSync(Dictionary<string, string> lang)
        {
            var title = SharedUtilities.GetTranslation(lang, "StatusKeeper_ManualSync_Label");
            var description = SharedUtilities.GetTranslation(lang, "StatusKeeper_Syncing");
            OperationQueue.Enqueue(title, description, async context =>
            {
                context.SetCanCancel(false);
                var result = await SyncPersistentVariables();
                var message = BuildSyncMessage("Queue_StatusKeeper_ManualComplete",
                    result.updateCount, result.fileCount, result.lodSyncCount);
                LogStatic(message);
                if (App.Current is App app && app.MainWindow is MainWindow mw)
                    mw.ShowSuccessInfo(message);
            }, "statuskeeper-sync");
        }

        private static string BuildSyncMessage(string baseKey, int updateCount, int fileCount, int lodSyncCount)
        {
            var rootLang = SharedUtilities.LoadLanguageDictionary();
            var message = string.Format(SharedUtilities.GetTranslation(rootLang, baseKey), updateCount, fileCount);
            if (lodSyncCount > 0)
            {
                message += string.Format(
                    SharedUtilities.GetTranslation(rootLang, "Queue_StatusKeeper_LodSuffix"), lodSyncCount);
            }
            return message;
        }
    }
}
