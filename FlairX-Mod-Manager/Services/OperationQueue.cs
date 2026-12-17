using Microsoft.UI.Dispatching;
using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Threading;
using System.Threading.Tasks;

namespace FlairX_Mod_Manager.Services
{
    public enum OperationState
    {
        Queued,
        Running,
        Completed,
        Failed,
        Cancelled
    }

    /// <summary>
    /// Passed to a queued operation. Work runs on the UI thread so existing async
    /// page/dialog code can be reused; long blocking work inside it must be awaited.
    /// </summary>
    public sealed class QueueOperationContext
    {
        private readonly QueueOperationItem _item;

        internal QueueOperationContext(QueueOperationItem item, CancellationToken token)
        {
            _item = item;
            CancellationToken = token;
        }

        public CancellationToken CancellationToken { get; }

        public string Title => _item.Title;

        public void Report(string? description = null, double? progress = null, bool? indeterminate = null)
        {
            OperationQueue.RunOnUi(() =>
            {
                if (_item.State != OperationState.Running)
                    return;
                if (description != null)
                    _item.Description = description;
                if (indeterminate.HasValue)
                    _item.IsIndeterminate = indeterminate.Value;
                if (progress.HasValue)
                {
                    _item.Progress = Math.Clamp(progress.Value, 0, 100);
                    _item.IsIndeterminate = false;
                }
                OperationQueue.NotifyChanged();
            });
        }

        public void SetCanCancel(bool canCancel)
        {
            OperationQueue.RunOnUi(() =>
            {
                if (_item.State == OperationState.Running)
                    _item.CanCancel = canCancel;
            });
        }

        public void ThrowIfCancellationRequested() => CancellationToken.ThrowIfCancellationRequested();
    }

    public sealed class QueueOperationItem : INotifyPropertyChanged
    {
        internal Func<QueueOperationContext, Task> Work { get; }
        internal CancellationTokenSource? CancellationSource { get; set; }
        internal int SortOrder { get; set; }
        internal DateTime FinishedAt { get; set; }
        internal bool RecordHistory { get; init; } = true;

        public Guid Id { get; } = Guid.NewGuid();
        public string Title { get; }
        public string? Tag { get; init; }
        public string CancelText { get; init; } = "Cancel";
        public string RetryText { get; init; } = "Retry";
        public string RemoveText { get; init; } = "Remove";
        public string MoveUpText { get; init; } = "Move up";
        public string MoveDownText { get; init; } = "Move down";
        internal Action? OnDiscard { get; init; }

        private string _description;
        public string Description
        {
            get => _description;
            internal set => SetField(ref _description, value);
        }

        private string? _errorMessage;
        public string? ErrorMessage
        {
            get => _errorMessage;
            internal set => SetField(ref _errorMessage, value);
        }

        private OperationState _state = OperationState.Queued;
        public OperationState State
        {
            get => _state;
            internal set
            {
                if (SetField(ref _state, value))
                    OnPropertyChanged(nameof(StateGlyph));
            }
        }

        public string StateGlyph => State switch
        {
            OperationState.Completed => "\uE73E",
            OperationState.Cancelled => "\uE711",
            OperationState.Failed => "\uE7BA",
            OperationState.Running => "\uE895",
            _ => "\uE823"
        };

        private double _progress;
        public double Progress
        {
            get => _progress;
            internal set
            {
                if (SetField(ref _progress, value))
                    OnPropertyChanged(nameof(ProgressText));
            }
        }

        public string ProgressText => $"{Math.Round(Progress):0}%";

        private bool _isIndeterminate = true;
        public bool IsIndeterminate
        {
            get => _isIndeterminate;
            internal set => SetField(ref _isIndeterminate, value);
        }

        private bool _canCancel = true;
        public bool CanCancel
        {
            get => _canCancel;
            internal set => SetField(ref _canCancel, value);
        }

        private bool _isCancelling;
        public bool IsCancelling
        {
            get => _isCancelling;
            internal set => SetField(ref _isCancelling, value);
        }

        internal QueueOperationItem(
            string title,
            string description,
            Func<QueueOperationContext, Task> work,
            string cancelText,
            string retryText,
            string removeText,
            string moveUpText,
            string moveDownText)
        {
            Title = title;
            _description = description;
            Work = work;
            CancelText = cancelText;
            RetryText = retryText;
            RemoveText = removeText;
            MoveUpText = moveUpText;
            MoveDownText = moveDownText;
        }

        public event PropertyChangedEventHandler? PropertyChanged;

        private bool SetField<T>(ref T field, T value, [CallerMemberName] string? propertyName = null)
        {
            if (EqualityComparer<T>.Default.Equals(field, value))
                return false;
            field = value;
            OnPropertyChanged(propertyName);
            return true;
        }

        private void OnPropertyChanged([CallerMemberName] string? propertyName = null)
            => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
    }

    /// <summary>
    /// Session-only, FIFO operation queue. There is one active operation at a time.
    /// The queue is not persisted between application runs.
    /// </summary>
    public static class OperationQueue
    {
        private static readonly ObservableCollection<QueueOperationItem> _pending = new();
        private static readonly ObservableCollection<QueueOperationItem> _active = new();
        private static readonly ObservableCollection<QueueOperationItem> _history = new();
        private static readonly ObservableCollection<QueueOperationItem> _failed = new();
        public static ReadOnlyObservableCollection<QueueOperationItem> Pending { get; } = new(_pending);
        public static ObservableCollection<QueueOperationItem> PendingItems => _pending;
        public static ReadOnlyObservableCollection<QueueOperationItem> Active { get; } = new(_active);
        public static ReadOnlyObservableCollection<QueueOperationItem> History { get; } = new(_history);
        public static ReadOnlyObservableCollection<QueueOperationItem> Failed { get; } = new(_failed);

        private static DispatcherQueue? _dispatcher;
        private static bool _processing;
        private static bool _shutdown;
        private static int _nextOrder;

        public static event EventHandler? Changed;

        public static QueueOperationItem? ActiveOperation => _active.Count > 0 ? _active[0] : null;
        public static int ActiveAndQueuedCount => _active.Count + _pending.Count;

        public static void Initialize(DispatcherQueue? dispatcher)
        {
            _dispatcher = dispatcher ?? DispatcherQueue.GetForCurrentThread();
        }

        internal static void RunOnUi(Action action)
        {
            var dispatcher = _dispatcher ?? DispatcherQueue.GetForCurrentThread();
            if (dispatcher == null || dispatcher.HasThreadAccess)
            {
                action();
                return;
            }
            dispatcher.TryEnqueue(() => action());
        }

        internal static void NotifyChanged()
        {
            if (_dispatcher == null || _dispatcher.HasThreadAccess)
                Changed?.Invoke(null, EventArgs.Empty);
            else
                _dispatcher.TryEnqueue(() => Changed?.Invoke(null, EventArgs.Empty));
        }

        private static string Translate(string key)
        {
            return SharedUtilities.GetTranslation(SharedUtilities.LoadLanguageDictionary(), key);
        }

        /// <summary>
        /// Adds an operation to the end of the queue. Must be called on the UI thread.
        /// If a queued/running operation has the same dedupeKey, it is returned instead.
        /// </summary>
        public static QueueOperationItem Enqueue(
            string title,
            string description,
            Func<QueueOperationContext, Task> work,
            string? dedupeKey = null,
            string? tag = null,
            Action? onDiscard = null,
            bool recordHistory = true)
        {
            if (_dispatcher == null)
                Initialize(DispatcherQueue.GetForCurrentThread());

            if (_dispatcher != null && !_dispatcher.HasThreadAccess)
                throw new InvalidOperationException("OperationQueue.Enqueue must be called on the UI thread.");

            if (!string.IsNullOrEmpty(dedupeKey))
            {
                var existing = _pending.Concat(_active)
                    .FirstOrDefault(i => i.Tag == dedupeKey && (i.State == OperationState.Queued || i.State == OperationState.Running));
                if (existing != null)
                {
                    // A caller that prepared a temporary staging directory for the duplicate
                    // request owns that directory and must clean it immediately.
                    onDiscard?.Invoke();
                    return existing;
                }
            }

            var item = new QueueOperationItem(
                title,
                description,
                work,
                Translate("Queue_Cancel"),
                Translate("Queue_Retry"),
                Translate("Queue_Remove"),
                Translate("Queue_MoveUp"),
                Translate("Queue_MoveDown"))
            {
                Tag = dedupeKey,
                OnDiscard = onDiscard,
                RecordHistory = recordHistory
            };
            item.SortOrder = _nextOrder++;
            _pending.Add(item);
            NotifyChanged();
            StartWorker();
            return item;
        }

        private static void StartWorker()
        {
            if (_processing || _shutdown)
                return;

            _processing = true;
            _ = ProcessAsync();
        }

        private static async Task ProcessAsync()
        {
            try
            {
                while (!_shutdown)
                {
                    var next = _pending.OrderBy(i => i.SortOrder).FirstOrDefault();
                    if (next == null)
                        break;

                    _pending.Remove(next);
                    _active.Add(next);
                    next.State = OperationState.Running;
                    next.IsIndeterminate = true;
                    next.Progress = 0;
                    next.CanCancel = true;
                    next.IsCancelling = false;
                    next.ErrorMessage = null;

                    using var cts = new CancellationTokenSource();
                    next.CancellationSource = cts;
                    var context = new QueueOperationContext(next, cts.Token);
                    NotifyChanged();

                    try
                    {
                        await next.Work(context);
                        if (cts.IsCancellationRequested)
                            throw new OperationCanceledException(cts.Token);

                        next.Progress = 100;
                        next.IsIndeterminate = false;
                        next.Description = Translate("Queue_Finished");
                        next.State = OperationState.Completed;
                    }
                    catch (OperationCanceledException)
                    {
                        next.State = OperationState.Cancelled;
                        next.IsIndeterminate = false;
                        next.Description = Translate("Queue_Cancelled");
                    }
                    catch (Exception ex)
                    {
                        Logger.LogError($"Queued operation failed: {next.Title}", ex);
                        next.State = OperationState.Failed;
                        next.ErrorMessage = string.IsNullOrWhiteSpace(ex.Message) ? ex.GetType().Name : ex.Message;
                        next.IsIndeterminate = false;
                    }
                    finally
                    {
                        next.CancellationSource = null;
                        next.FinishedAt = DateTime.Now;
                        _active.Remove(next);
                        if (next.State == OperationState.Failed)
                        {
                            _failed.Insert(0, next);
                        }
                        else if (next.State == OperationState.Cancelled)
                        {
                            // A user-cancelled task is dismissed instead of being re-added as
                            // a history entry. This also prevents a cancelled job from looking
                            // like it came back to the queue.
                            next.OnDiscard?.Invoke();
                        }
                        else if (next.RecordHistory)
                        {
                            _history.Insert(0, next);
                        }
                        NotifyChanged();
                    }
                }
            }
            catch (Exception ex)
            {
                Logger.LogError("Operation queue worker crashed", ex);
            }
            finally
            {
                _processing = false;
                if (!_shutdown && _pending.Count > 0)
                    StartWorker();
            }
        }

        /// <summary>Requests cooperative cancellation for the currently running operation.</summary>
        public static bool Cancel(QueueOperationItem item)
        {
            if (item.State != OperationState.Running || !item.CanCancel || item.IsCancelling)
                return false;

            item.IsCancelling = true;
            item.CanCancel = false;
            item.CancellationSource?.Cancel();
            NotifyChanged();
            return true;
        }

        public static void Remove(QueueOperationItem item)
        {
            if (item.State == OperationState.Queued)
            {
                _pending.Remove(item);
                item.OnDiscard?.Invoke();
                NotifyChanged();
                return;
            }

            if (item.State == OperationState.Completed || item.State == OperationState.Cancelled)
            {
                _history.Remove(item);
                item.OnDiscard?.Invoke();
                NotifyChanged();
            }
            else if (item.State == OperationState.Failed)
            {
                _failed.Remove(item);
                item.OnDiscard?.Invoke();
                NotifyChanged();
            }
        }

        public static void Retry(QueueOperationItem item)
        {
            if (item.State != OperationState.Failed)
                return;

            _failed.Remove(item);
            item.ErrorMessage = null;
            item.Progress = 0;
            item.IsIndeterminate = true;
            item.IsCancelling = false;
            item.CanCancel = true;
            item.State = OperationState.Queued;
            item.SortOrder = _nextOrder++;
            _pending.Add(item);
            NotifyChanged();
            StartWorker();
        }

        public static void ClearFinished()
        {
            foreach (var item in _history.Concat(_failed).ToList())
                item.OnDiscard?.Invoke();
            _history.Clear();
            _failed.Clear();
            NotifyChanged();
        }

        public static bool MovePending(QueueOperationItem item, int delta)
        {
            if (item.State != OperationState.Queued)
                return false;

            int index = _pending.IndexOf(item);
            int target = index + delta;
            if (index < 0 || target < 0 || target >= _pending.Count)
                return false;

            _pending.Move(index, target);
            for (int i = 0; i < _pending.Count; i++)
                _pending[i].SortOrder = i;
            NotifyChanged();
            return true;
        }

        /// <summary>Applies the order produced by a drag &amp; drop reorder to all queued items.</summary>
        public static void ApplyPendingOrder(IReadOnlyList<QueueOperationItem> ordered)
        {
            var known = _pending.ToHashSet();
            var valid = ordered.Where(known.Contains).ToList();
            if (valid.Count != _pending.Count)
                return;

            for (int i = 0; i < valid.Count; i++)
                valid[i].SortOrder = i;

            for (int i = 0; i < valid.Count; i++)
            {
                if (!ReferenceEquals(_pending[i], valid[i]))
                {
                    _pending.Move(_pending.IndexOf(valid[i]), i);
                }
            }
            NotifyChanged();
        }

        /// <summary>Cancels work and drops queued items when the application is closing.</summary>
        public static void Shutdown()
        {
            _shutdown = true;
            var active = ActiveOperation;
            if (active != null && active.CanCancel && !active.IsCancelling)
            {
                active.IsCancelling = true;
                active.CanCancel = false;
                active.CancellationSource?.Cancel();
            }
            foreach (var item in _pending.ToList())
                item.OnDiscard?.Invoke();
            _pending.Clear();
            NotifyChanged();
        }
    }
}
