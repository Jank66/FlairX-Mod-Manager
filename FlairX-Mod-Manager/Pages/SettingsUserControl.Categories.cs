using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Linq;
using FlairX_Mod_Manager;

namespace FlairX_Mod_Manager.Pages
{
    public sealed class CategorySelectionItem : INotifyPropertyChanged
    {
        public string Name { get; }
        private bool _isSelected;

        public CategorySelectionItem(string name)
        {
            Name = name;
        }

        public bool IsSelected
        {
            get => _isSelected;
            set
            {
                if (_isSelected == value) return;
                _isSelected = value;
                PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(IsSelected)));
            }
        }

        public event PropertyChangedEventHandler? PropertyChanged;
    }

    public sealed partial class SettingsUserControl
    {
        private void LoadCategoryManagement()
        {
            var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
            if (string.IsNullOrEmpty(gameTag))
                return;

            var pinnedCategories = SettingsManager.GetPinnedCategories(gameTag);
            PinnedCategoriesItemsControl.ItemsSource =
                new System.Collections.ObjectModel.ObservableCollection<string>(pinnedCategories);

            var hiddenCategories = SettingsManager.GetHiddenCategories(gameTag);
            HiddenCategoriesItemsControl.ItemsSource =
                new System.Collections.ObjectModel.ObservableCollection<string>(hiddenCategories);

            var shuffleExcludedCategories = SettingsManager.GetShuffleExcludedCategories(gameTag);
            ShuffleExcludedCategoriesItemsControl.ItemsSource =
                new System.Collections.ObjectModel.ObservableCollection<string>(shuffleExcludedCategories);

            var conflictExcludedCategories = SettingsManager.GetConflictExcludedCategories(gameTag);
            ConflictExcludedCategoriesItemsControl.ItemsSource =
                new System.Collections.ObjectModel.ObservableCollection<string>(conflictExcludedCategories);

            RefreshAvailableCategories();
        }

        private void RefreshAvailableCategories()
        {
            var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
            if (string.IsNullOrEmpty(gameTag))
                return;

            var modsPath = PathManager.GetModsPath();
            if (!Directory.Exists(modsPath))
                return;

            var allCategories = Directory.GetDirectories(modsPath)
                .Select(Path.GetFileName)
                .Where(name => !string.IsNullOrEmpty(name))
                .Select(name => name!)
                .OrderBy(name => name)
                .ToList();

            var pinnedCategories = SettingsManager.GetPinnedCategories(gameTag);
            var hiddenCategories = SettingsManager.GetHiddenCategories(gameTag);
            var shuffleExcludedCategories = SettingsManager.GetShuffleExcludedCategories(gameTag);
            var conflictExcludedCategories = SettingsManager.GetConflictExcludedCategories(gameTag);

            var availableForPinning = allCategories
                .Where(c => !pinnedCategories.Contains(c) && !hiddenCategories.Contains(c))
                .ToList();
            AddPinnedCategoriesListView.ItemsSource = availableForPinning
                .Select(name => new CategorySelectionItem(name))
                .ToList();
            AddPinnedCategoriesButton.IsEnabled = availableForPinning.Count > 0;

            var availableForHiding = allCategories
                .Where(c => !hiddenCategories.Contains(c) && !pinnedCategories.Contains(c))
                .ToList();
            AddHiddenCategoriesListView.ItemsSource = availableForHiding
                .Select(name => new CategorySelectionItem(name))
                .ToList();
            AddHiddenCategoriesButton.IsEnabled = availableForHiding.Count > 0;

            var availableForShuffleExclusion = allCategories
                .Where(c => !shuffleExcludedCategories.Contains(c))
                .ToList();
            AddShuffleExcludedCategoriesListView.ItemsSource = availableForShuffleExclusion
                .Select(name => new CategorySelectionItem(name))
                .ToList();
            AddShuffleExcludedCategoriesButton.IsEnabled = availableForShuffleExclusion.Count > 0;

            var availableForConflictExclusion = allCategories
                .Where(c => !conflictExcludedCategories.Contains(c))
                .ToList();
            AddConflictExcludedCategoriesListView.ItemsSource = availableForConflictExclusion
                .Select(name => new CategorySelectionItem(name))
                .ToList();
            AddConflictExcludedCategoriesButton.IsEnabled = availableForConflictExclusion.Count > 0;
        }

        private static List<string> GetSelectedCategories(ListView listView)
        {
            return listView.Items.OfType<CategorySelectionItem>()
                .Where(item => item.IsSelected)
                .Select(item => item.Name)
                .ToList();
        }

        private static void ClearPickerSelection(ListView listView)
        {
            foreach (var item in listView.Items.OfType<CategorySelectionItem>())
                item.IsSelected = false;
        }

        private static void UpdateEmptyState(ListView listView, TextBlock emptyText)
        {
            bool hasItems = listView.Items.Count > 0;
            listView.Visibility = hasItems ? Visibility.Visible : Visibility.Collapsed;
            emptyText.Visibility = hasItems ? Visibility.Collapsed : Visibility.Visible;
        }

        private void AddPinnedCategoriesFlyout_Opening(object sender, object e)
        {
            RefreshAvailableCategories();
            ClearPickerSelection(AddPinnedCategoriesListView);
            UpdateEmptyState(AddPinnedCategoriesListView, AddPinnedCategoriesEmptyText);
            UpdateCategoryPickerSelectionTexts();
        }

        private void UpdateCategoryManagementTexts(Dictionary<string, string> lang)
        {
            var addText = SharedUtilities.GetTranslation(lang, "Add") ?? "Add";
            var cancelText = SharedUtilities.GetTranslation(lang, "Cancel") ?? "Cancel";
            var noCategoriesText = SharedUtilities.GetTranslation(lang, "ModImporter_NoCategories")
                ?? "No categories found. Create category folders first.";

            AddPinnedCategoriesButtonText.Text = addText;
            AddPinnedCategoriesConfirmText.Text = addText;
            AddPinnedCategoriesCancelText.Text = cancelText;
            AddPinnedCategoriesTitle.Text = SharedUtilities.GetTranslation(lang, "SettingsPage_PinnedCategories_Placeholder")
                ?? "Select categories to pin...";
            AddPinnedCategoriesEmptyText.Text = noCategoriesText;

            AddHiddenCategoriesButtonText.Text = addText;
            AddHiddenCategoriesConfirmText.Text = addText;
            AddHiddenCategoriesCancelText.Text = cancelText;
            AddHiddenCategoriesTitle.Text = SharedUtilities.GetTranslation(lang, "SettingsPage_HiddenCategories_Placeholder")
                ?? "Select categories to hide...";
            AddHiddenCategoriesEmptyText.Text = noCategoriesText;

            AddShuffleExcludedCategoriesButtonText.Text = addText;
            AddShuffleExcludedCategoriesConfirmText.Text = addText;
            AddShuffleExcludedCategoriesCancelText.Text = cancelText;
            AddShuffleExcludedCategoriesTitle.Text = SharedUtilities.GetTranslation(lang, "SettingsPage_ShuffleExcludedCategories_Placeholder")
                ?? "Select categories to exclude from shuffle...";
            AddShuffleExcludedCategoriesEmptyText.Text = noCategoriesText;

            AddConflictExcludedCategoriesButtonText.Text = addText;
            AddConflictExcludedCategoriesConfirmText.Text = addText;
            AddConflictExcludedCategoriesCancelText.Text = cancelText;
            AddConflictExcludedCategoriesTitle.Text = SharedUtilities.GetTranslation(lang, "SettingsPage_ConflictExcludedCategories_Placeholder")
                ?? "Select categories to exclude from conflicts...";
            AddConflictExcludedCategoriesEmptyText.Text = noCategoriesText;
            UpdateCategoryPickerSelectionTexts();
        }

        private void AddHiddenCategoriesFlyout_Opening(object sender, object e)
        {
            RefreshAvailableCategories();
            ClearPickerSelection(AddHiddenCategoriesListView);
            UpdateEmptyState(AddHiddenCategoriesListView, AddHiddenCategoriesEmptyText);
            UpdateCategoryPickerSelectionTexts();
        }

        private void AddShuffleExcludedCategoriesFlyout_Opening(object sender, object e)
        {
            RefreshAvailableCategories();
            ClearPickerSelection(AddShuffleExcludedCategoriesListView);
            UpdateEmptyState(AddShuffleExcludedCategoriesListView, AddShuffleExcludedCategoriesEmptyText);
            UpdateCategoryPickerSelectionTexts();
        }

        private void AddConflictExcludedCategoriesFlyout_Opening(object sender, object e)
        {
            RefreshAvailableCategories();
            ClearPickerSelection(AddConflictExcludedCategoriesListView);
            UpdateEmptyState(AddConflictExcludedCategoriesListView, AddConflictExcludedCategoriesEmptyText);
            UpdateCategoryPickerSelectionTexts();
        }

        private void CategoryPickerCheckBox_Click(object sender, RoutedEventArgs e)
        {
            UpdateCategoryPickerSelectionTexts();
        }

        private static void UpdateConfirmText(ListView listView, TextBlock confirmText, string addText)
        {
            int selectedCount = listView.Items.OfType<CategorySelectionItem>().Count(item => item.IsSelected);
            confirmText.Text = selectedCount > 0 ? $"{addText} ({selectedCount})" : addText;
        }

        private void UpdateCategoryPickerSelectionTexts()
        {
            var lang = SharedUtilities.LoadLanguageDictionary();
            var addText = SharedUtilities.GetTranslation(lang, "Add") ?? "Add";
            UpdateConfirmText(AddPinnedCategoriesListView, AddPinnedCategoriesConfirmText, addText);
            UpdateConfirmText(AddHiddenCategoriesListView, AddHiddenCategoriesConfirmText, addText);
            UpdateConfirmText(AddShuffleExcludedCategoriesListView, AddShuffleExcludedCategoriesConfirmText, addText);
            UpdateConfirmText(AddConflictExcludedCategoriesListView, AddConflictExcludedCategoriesConfirmText, addText);
        }

        private void ApplySelectedCategories(ListView listView, Flyout flyout, Action<string, string> addCategory)
        {
            var selected = GetSelectedCategories(listView);
            flyout.Hide();
            if (selected.Count == 0)
                return;

            var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
            if (string.IsNullOrEmpty(gameTag))
                return;

            foreach (var categoryName in selected)
                addCategory(gameTag, categoryName);

            _categoryManagementChanged = true;
            LoadCategoryManagement();
        }

        private void AddPinnedCategoriesConfirm_Click(object sender, RoutedEventArgs e) =>
            ApplySelectedCategories(AddPinnedCategoriesListView, AddPinnedCategoriesFlyout, SettingsManager.AddPinnedCategory);

        private void AddPinnedCategoriesCancel_Click(object sender, RoutedEventArgs e) =>
            AddPinnedCategoriesFlyout.Hide();

        private void AddHiddenCategoriesConfirm_Click(object sender, RoutedEventArgs e) =>
            ApplySelectedCategories(AddHiddenCategoriesListView, AddHiddenCategoriesFlyout, SettingsManager.AddHiddenCategory);

        private void AddHiddenCategoriesCancel_Click(object sender, RoutedEventArgs e) =>
            AddHiddenCategoriesFlyout.Hide();

        private void AddShuffleExcludedCategoriesConfirm_Click(object sender, RoutedEventArgs e) =>
            ApplySelectedCategories(AddShuffleExcludedCategoriesListView, AddShuffleExcludedCategoriesFlyout, SettingsManager.AddShuffleExcludedCategory);

        private void AddShuffleExcludedCategoriesCancel_Click(object sender, RoutedEventArgs e) =>
            AddShuffleExcludedCategoriesFlyout.Hide();

        private void AddConflictExcludedCategoriesConfirm_Click(object sender, RoutedEventArgs e) =>
            ApplySelectedCategories(AddConflictExcludedCategoriesListView, AddConflictExcludedCategoriesFlyout, SettingsManager.AddConflictExcludedCategory);

        private void AddConflictExcludedCategoriesCancel_Click(object sender, RoutedEventArgs e) =>
            AddConflictExcludedCategoriesFlyout.Hide();

        private void RemovePinnedCategory_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button button && button.Tag is string categoryName)
            {
                var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
                SettingsManager.RemovePinnedCategory(gameTag, categoryName);
                _categoryManagementChanged = true;
                LoadCategoryManagement();
            }
        }

        private void RemoveHiddenCategory_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button button && button.Tag is string categoryName)
            {
                var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
                SettingsManager.RemoveHiddenCategory(gameTag, categoryName);
                _categoryManagementChanged = true;
                LoadCategoryManagement();
            }
        }

        private void RemoveShuffleExcludedCategory_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button button && button.Tag is string categoryName)
            {
                var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
                SettingsManager.RemoveShuffleExcludedCategory(gameTag, categoryName);
                _categoryManagementChanged = true;
                LoadCategoryManagement();
            }
        }

        private void RemoveConflictExcludedCategory_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button button && button.Tag is string categoryName)
            {
                var gameTag = SettingsManager.GetGameTagFromIndex(SettingsManager.Current.SelectedGameIndex);
                SettingsManager.RemoveConflictExcludedCategory(gameTag, categoryName);
                _categoryManagementChanged = true;
                LoadCategoryManagement();
            }
        }
    }
}
