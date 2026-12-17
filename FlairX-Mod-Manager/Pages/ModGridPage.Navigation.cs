using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.IO;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Threading.Tasks;

namespace FlairX_Mod_Manager.Pages
{
    /// <summary>
    /// ModGridPage partial class - Navigation and lifecycle management
    /// </summary>
    public sealed partial class ModGridPage : Page
    {
        public static void LogToGridLog(string message, [CallerMemberName] string? callerName = null, [CallerFilePath] string? callerFile = null)
        {
            // Delegate to centralized Logger
            Logger.LogGrid(message, callerName, callerFile);
        }

        protected override void OnNavigatedTo(NavigationEventArgs e)
        {
            Logger.LogMethodEntry($"Navigation parameter: {e.Parameter?.ToString() ?? "null"}");
            Logger.LogInfo($"OnNavigatedTo: Parameter = {e.Parameter?.ToString() ?? "null"}");
            base.OnNavigatedTo(e);
            
            Logger.LogInfo("Setting up translations for ModGridPage");
            UpdateTranslations();
            if (e.Parameter is string modName && !string.IsNullOrEmpty(modName))
            {
                // Open mod details for given name using new category-based structure
                var modLibraryPath = FlairX_Mod_Manager.SettingsManager.GetCurrentXXMIModsDirectory();
                
                var modDir = FindModFolderPath(modLibraryPath, modName);
                if (!string.IsNullOrEmpty(modDir))
                {
                    var modJsonPath = Path.Combine(modDir, "mod.json");
                    if (File.Exists(modJsonPath))
                    {
                        var json = Services.FileAccessQueue.ReadAllText(modJsonPath);
                        CategoryTitle.Text = $"Mod details: {modName}";
                        // You can add mod details display in grid here
                        // Example: display JSON in TextBlock
                        ModsGrid.ItemsSource = new[] { json };
                        return;
                    }
                }
            }
            if (e.Parameter is string parameter && !string.IsNullOrEmpty(parameter))
            {
                // SEPARATE NAVIGATION SYSTEMS FOR EACH MODE
                
                if (parameter == "Categories")
                {
                    // ALWAYS load categories when the parameter is "Categories"
                    _currentViewMode = ViewMode.Categories;
                    LoadCategories();
                    CategoryBackButton.Visibility = Visibility.Collapsed;
                    return;
                }
                else if (parameter.StartsWith("CategoryInCategoryMode:"))
                {
                    var category = parameter.Substring("CategoryInCategoryMode:".Length);
                    
                    // Force category mode and load specific category
                    _currentViewMode = ViewMode.Categories;
                    LoadCategoryInCategoryMode(category);
                    // Visibility is handled by LoadCategoryInCategoryMode
                }
                else if (parameter.StartsWith("Category:"))
                {
                    var category = parameter.Substring("Category:".Length);
                    
                    // PRESERVE THE CURRENT VIEW MODE - DON'T LET ANYTHING CHANGE IT
                    var preservedViewMode = CurrentViewMode;
                    
                    _currentCategory = category;
                    CategoryTitle.Text = category;
                    LoadModsByCategory(category);
                    CategoryBackButton.Visibility = Visibility.Visible;
                    
                    // FORCE THE VIEW MODE TO STAY THE SAME
                    _currentViewMode = preservedViewMode;
                    
                    // Don't update MainWindow button - let MainWindow manage its own button state
                }
                else
                {
                    // Legacy navigation - CHECK MAINWINDOW VIEW MODE
                    bool shouldLoadCategories = false;
                    if (App.Current is App app && app.MainWindow is MainWindow mainWindow)
                    {
                        shouldLoadCategories = mainWindow.IsCurrentlyInCategoryMode();
                    }
                    
                    if (shouldLoadCategories && !string.Equals(parameter, "Active", StringComparison.OrdinalIgnoreCase) && 
                        !string.Equals(parameter, "Broken", StringComparison.OrdinalIgnoreCase) &&
                        !string.Equals(parameter, "Outdated", StringComparison.OrdinalIgnoreCase) &&
                        !string.Equals(parameter, "NoPreviews", StringComparison.OrdinalIgnoreCase))
                    {
                        // In category mode, ignore legacy navigation and load categories (except for Active, Broken, Outdated)
                        _currentViewMode = ViewMode.Categories;
                        LoadCategories();
                        CategoryBackButton.Visibility = Visibility.Collapsed;
                    }
                    else
                    {
                        // In default mode, handle legacy navigation
                        _currentViewMode = ViewMode.Mods;
                        var character = parameter;
                        _currentCategory = character;
                        if (string.Equals(character, "other", StringComparison.OrdinalIgnoreCase))
                        {
                            var langDict = SharedUtilities.LoadLanguageDictionary();
                            CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Other_Mods");
                            LoadMods(character);
                        }
                        else if (string.Equals(character, "Active", StringComparison.OrdinalIgnoreCase))
                        {
                            var langDict = SharedUtilities.LoadLanguageDictionary();
                            CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Active_Mods");
                            LoadActiveModsOnly();
                        }
                        else if (string.Equals(character, "Broken", StringComparison.OrdinalIgnoreCase))
                        {
                            var langDict = SharedUtilities.LoadLanguageDictionary();
                            CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Broken_Mods");
                            LoadBrokenModsOnly();
                        }
                        else if (string.Equals(character, "Outdated", StringComparison.OrdinalIgnoreCase))
                        {
                            var langDict = SharedUtilities.LoadLanguageDictionary();
                            CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Outdated_Mods");
                            LoadOutdatedModsOnly();
                        }
                        else
                        {
                            CategoryTitle.Text = character;
                            LoadMods(character);
                        }
                        CategoryBackButton.Visibility = Visibility.Visible;
                    }
                }
            }
            else
            {
                // Check if we're returning from mod details and should restore previous state
                if (_wasInCategoryMode && !string.IsNullOrEmpty(_currentCategory))
                {
                    // Restore the previous view mode and category
                    CurrentViewMode = _previousViewMode;
                    
                    if (_previousViewMode == ViewMode.Categories)
                    {
                        // Return to category tiles view - CurrentViewMode setter will handle loading
                        CategoryBackButton.Visibility = Visibility.Collapsed;
                    }
                    else
                    {
                        // Return to category mods view
                        CategoryTitle.Text = _currentCategory;
                        LoadModsByCategory(_currentCategory);
                        CategoryBackButton.Visibility = Visibility.Visible;
                    }
                    
                    _wasInCategoryMode = false; // Reset flag
                }
                else
                {
                    // Default navigation (null parameter) - CHECK MAINWINDOW VIEW MODE
                    _currentCategory = null;
                    
                    // Check MainWindow view mode to determine what to load
                    bool shouldLoadCategories = false;
                    if (App.Current is App app && app.MainWindow is MainWindow mainWindow)
                    {
                        shouldLoadCategories = mainWindow.IsCurrentlyInCategoryMode();
                    }
                    
                    if (shouldLoadCategories)
                    {
                        // CATEGORY MODE: Load categories and set correct view mode
                        _currentViewMode = ViewMode.Categories;
                        LoadCategories();
                    }
                    else
                    {
                        // DEFAULT MODE: Load all mods and set correct view mode
                        _currentViewMode = ViewMode.Mods;
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_All_Mods");
                        LoadAllMods();
                    }
                    CategoryBackButton.Visibility = Visibility.Collapsed;
                }
            }
            
            // Don't update MainWindow button - let MainWindow manage its own button state
        }

        protected override void OnNavigatedFrom(NavigationEventArgs e)
        {
            base.OnNavigatedFrom(e);
            
            // KEEP EVERYTHING IN MEMORY - don't clear grid or collections
            // This prevents memory spikes when navigating back to the page
            // The cached collection and images stay loaded for instant access
            LogToGridLog("NAVIGATION: Keeping ModGridPage data in memory for fast return");
        }

        public void FilterMods(string query)
        {
            if (string.IsNullOrEmpty(query))
            {
                // Clear search - return to appropriate view based on previous state
                _isSearchActive = false;
                
                if (_previousCategory != null)
                {
                    // Return to previous category if it exists
                    _currentCategory = _previousCategory;
                    if (string.Equals(_previousCategory, "Active", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Active_Mods");
                        LoadActiveModsOnly();
                    }
                    else if (string.Equals(_previousCategory, "Broken", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Broken_Mods");
                        LoadBrokenModsOnly();
                    }
                    else if (string.Equals(_previousCategory, "Outdated", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Outdated_Mods");
                        LoadOutdatedModsOnly();
                    }
                    else if (string.Equals(_previousCategory, "NoPreviews", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_No_Previews");
                        LoadNoPreviewModsOnly();
                    }
                    else if (string.Equals(_previousCategory, "Duplicates", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Duplicates");
                        LoadDuplicateModsOnly();
                    }
                    else if (string.Equals(_previousCategory, "other", StringComparison.OrdinalIgnoreCase))
                    {
                        var langDict = SharedUtilities.LoadLanguageDictionary();
                        CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_Other_Mods");
                        LoadMods(_previousCategory);
                    }
                    else
                    {
                        CategoryTitle.Text = _previousCategory;
                        LoadMods(_previousCategory);
                    }
                }
                else
                {
                    // Default to All Mods if available
                    _currentCategory = null;
                    var langDict = SharedUtilities.LoadLanguageDictionary();
                    CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Category_All_Mods");
                    LoadAllMods();
                }
                _previousCategory = null; // Clear previous category after restoration
                // Scroll view to top after clearing search
                ModsScrollViewer?.ChangeView(0, 0, 1);
            }
            else
            {
                if (!_isSearchActive)
                {
                    _previousCategory = _currentCategory;
                    _isSearchActive = true;
                }

                var langDict = SharedUtilities.LoadLanguageDictionary();
                CategoryTitle.Text = SharedUtilities.GetTranslation(langDict, "Search_Results");

                // Search the in-memory ModListManager cache instead of reading every mod.json.
                // Only the first small batch becomes ModTiles; scrolling loads the rest.
                bool hideBroken = SettingsManager.Current.HideBrokenMods;
                bool hideNSFW = SettingsManager.Current.HideNSFWMods;
                var queryText = query;
                var matchingInfos = ModListManager.GetAllMods()
                    .Where(m => !(hideBroken && m.IsBroken))
                    .Where(m => !(hideNSFW && m.IsNSFW))
                    .Where(m =>
                        (!string.IsNullOrEmpty(m.Name) && m.Name.Contains(queryText, StringComparison.OrdinalIgnoreCase)) ||
                        (!string.IsNullOrEmpty(m.Author) && m.Author.Contains(queryText, StringComparison.OrdinalIgnoreCase)) ||
                        (!string.IsNullOrEmpty(m.Url) && m.Url.Contains(queryText, StringComparison.OrdinalIgnoreCase)))
                    .ToList();

                matchingInfos = OrderByPinned(matchingInfos, m => m.IsActive, m => m.IsFavorite)
                    .ThenBy(m => m.Name, StringComparer.OrdinalIgnoreCase)
                    .ToList();

                var searchData = new List<ModData>(matchingInfos.Count);
                foreach (var modInfo in matchingInfos)
                {
                    searchData.Add(new ModData
                    {
                        Name = modInfo.Name,
                        Directory = modInfo.Directory,
                        ImagePath = modInfo.ImagePath,
                        IsActive = modInfo.IsActive,
                        Category = modInfo.Category,
                        Author = modInfo.Author,
                        Url = modInfo.Url,
                        LastChecked = modInfo.LastChecked,
                        LastUpdated = modInfo.LastUpdated,
                        HasUpdate = modInfo.HasUpdate,
                        IsNSFW = modInfo.IsNSFW,
                        IsBroken = modInfo.IsBroken,
                        IsFavorite = modInfo.IsFavorite,
                        Character = modInfo.Character
                    });
                }

                _allModData = searchData;
                _lastLoadedModDataIndex = 0;
                _allMods.Clear();
                LoadMoreModTilesIncremental();

                if (ModsGrid.ItemsSource != _allMods)
                    ModsGrid.ItemsSource = _allMods;

                UpdateEmptyState();
                ModsScrollViewer?.ChangeView(0, 0, 1, false);

                _ = Task.Run(async () =>
                {
                    await Task.Delay(100);
                    DispatcherQueue.TryEnqueue(() => LoadVisibleImages());
                });
            }
        }

        private void LoadActiveMods()
        {
            try
            {
                // Active state comes from the folder names (DISABLED_ prefix), which are the
                // single source of truth. This used to parse ActiveMods.json as a
                // Dictionary<string,bool> while ModListManager wrote {LastUpdated, Mods[]},
                // so the two formats kept overwriting each other on every reload.
                var state = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
                foreach (var mod in ModListManager.GetAllMods())
                {
                    var cleanName = GetCleanModName(mod.Directory);
                    if (!string.IsNullOrEmpty(cleanName))
                        state[cleanName] = mod.IsActive;
                }

                _activeMods = state;
                Logger.LogInfo($"Loaded active state for {_activeMods.Count} mods from the mod list cache");
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to load active mods state", ex);
                _activeMods = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
            }
        }
        /// <summary>
        /// Sync _activeMods dictionary with actual folder state (DISABLED_ prefix)
        /// Call this after RebuildAllLists to ensure in-memory state matches disk
        /// </summary>
        private void SyncActiveModsWithFolders()
        {
            try
            {
                var modsPath = SettingsManager.GetCurrentXXMIModsDirectory();
                if (!Directory.Exists(modsPath)) return;

                var actualState = new Dictionary<string, bool>();

                // Scan all mods and check their actual state
                foreach (var categoryDir in Directory.GetDirectories(modsPath))
                {
                    foreach (var modDir in Directory.GetDirectories(categoryDir))
                    {
                        var dirName = Path.GetFileName(modDir);
                        var cleanName = GetCleanModName(dirName);
                        var isActive = IsModActive(dirName);
                        
                        actualState[cleanName] = isActive;
                    }
                }

                // Update _activeMods with actual state
                _activeMods = actualState;
                
                Logger.LogInfo($"Synced active mods state: {actualState.Count} mods");
            }
            catch (Exception ex)
            {
                Logger.LogError("Failed to sync active mods with folders", ex);
            }
        }



        private void UpdateTranslations()
        {
            var langDict = SharedUtilities.LoadLanguageDictionary();
            
            // Update search box placeholder
            if (TableSearchBox != null)
            {
                TableSearchBox.PlaceholderText = SharedUtilities.GetTranslation(langDict, "Search_Placeholder");
            }
            
            // Update exit table view text
            if (ExitTableViewItem != null)
            {
                ExitTableViewItem.Text = SharedUtilities.GetTranslation(langDict, "Exit_Table_View");
            }
            
            // Update activate/deactivate button texts in all mod tiles
            UpdateModTileTranslations();
        }
        
        private void UpdateModTileTranslations()
        {
            var langDict = SharedUtilities.LoadLanguageDictionary();
            var activateTranslation = SharedUtilities.GetTranslation(langDict, "ModTile_Activate");
            var deactivateTranslation = SharedUtilities.GetTranslation(langDict, "ModTile_Deactivate");
            
            // Update all ModTile objects in _allMods collection
            foreach (var modTile in _allMods)
            {
                modTile.ActivateText = activateTranslation;
                modTile.DeactivateText = deactivateTranslation;
            }
            
            // Also update items in ModsGrid if it has a different source
            if (ModsGrid.ItemsSource != null && ModsGrid.ItemsSource != _allMods)
            {
                if (ModsGrid.ItemsSource is IEnumerable<ModTile> modTiles)
                {
                    foreach (var modTile in modTiles)
                    {
                        modTile.ActivateText = activateTranslation;
                        modTile.DeactivateText = deactivateTranslation;
                    }
                }
            }
        }


    }
}
