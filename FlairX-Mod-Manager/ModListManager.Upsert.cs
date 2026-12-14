using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace FlairX_Mod_Manager
{
    public static partial class ModListManager
    {
        /// <summary>
        /// Updates one mod in the in-memory lists after an install/update,
        /// without rescanning the whole mod library.
        /// </summary>
        public static bool UpsertModFromFolder(string modDir)
        {
            try
            {
                if (string.IsNullOrWhiteSpace(modDir) || !Directory.Exists(modDir))
                {
                    return false;
                }

                var modJsonPath = Path.Combine(modDir, "mod.json");
                if (!File.Exists(modJsonPath))
                {
                    return false;
                }

                var categoryName = Directory.GetParent(modDir)?.Name;
                if (string.IsNullOrWhiteSpace(categoryName))
                {
                    return false;
                }

                var dirName = Path.GetFileName(modDir);
                var cleanName = GetCleanModName(dirName);
                var isActive = !dirName.StartsWith("DISABLED", StringComparison.OrdinalIgnoreCase);
                var gameTag = SettingsManager.CurrentSelectedGame ?? "ZZMI";

                var json = Services.FileAccessQueue.ReadAllText(modJsonPath);
                using var doc = JsonDocument.Parse(json);
                var root = doc.RootElement;

                var author = root.TryGetProperty("author", out var authorProp) ? authorProp.GetString() ?? "" : "";
                var url = root.TryGetProperty("url", out var urlProp) ? urlProp.GetString() ?? "" : "";
                var character = root.TryGetProperty("character", out var charProp) ? charProp.GetString() ?? "other" : "other";
                var isNSFW = root.TryGetProperty("isNSFW", out var nsfwProp) && nsfwProp.ValueKind == JsonValueKind.True;
                var isBroken = root.TryGetProperty("modBroken", out var brokenProp) && brokenProp.ValueKind == JsonValueKind.True;
                var statusKeeperSync = root.TryGetProperty("statusKeeperSync", out var syncProp) && syncProp.ValueKind != JsonValueKind.False;

                var lastChecked = DateTime.MinValue;
                if (root.TryGetProperty("dateChecked", out var checkedProp) && checkedProp.ValueKind == JsonValueKind.String)
                {
                    DateTime.TryParse(checkedProp.GetString(), out lastChecked);
                }

                var lastUpdated = DateTime.MinValue;
                if (root.TryGetProperty("dateUpdated", out var updatedProp) && updatedProp.ValueKind == JsonValueKind.String)
                {
                    DateTime.TryParse(updatedProp.GetString(), out lastUpdated);
                }

                var hasUpdate = false;
                if (root.TryGetProperty("gbChangeDate", out var gbChangeProp) &&
                    gbChangeProp.ValueKind == JsonValueKind.String &&
                    lastUpdated != DateTime.MinValue &&
                    DateTime.TryParse(gbChangeProp.GetString(), out var gbDate))
                {
                    hasUpdate = gbDate > lastUpdated;
                }

                var isFavorite = SettingsManager.IsModFavorite(gameTag, categoryName, cleanName);
                var imagePath = GetOptimalImagePath(modDir);

                lock (_listLock)
                {
                    _cachedMasterList ??= LoadMasterList();
                    var existing = _cachedMasterList.FirstOrDefault(m =>
                        (!string.IsNullOrEmpty(url) && string.Equals(m.Url, url, StringComparison.OrdinalIgnoreCase)) ||
                        (string.Equals(m.Category, categoryName, StringComparison.OrdinalIgnoreCase) &&
                         string.Equals(m.Name, cleanName, StringComparison.OrdinalIgnoreCase)));

                    if (existing == null)
                    {
                        existing = new ModInfo();
                        _cachedMasterList.Add(existing);
                    }

                    existing.Name = cleanName;
                    existing.Directory = dirName;
                    existing.Category = categoryName;
                    existing.Character = character;
                    existing.Author = author;
                    existing.Url = url;
                    existing.ImagePath = imagePath;
                    existing.LastChecked = lastChecked;
                    existing.LastUpdated = lastUpdated;
                    existing.IsActive = isActive;
                    existing.IsNSFW = isNSFW;
                    existing.IsBroken = isBroken;
                    existing.HasUpdate = hasUpdate;
                    existing.IsFavorite = isFavorite;
                    existing.StatusKeeperSync = statusKeeperSync;

                    SaveMasterList(_cachedMasterList);
                    UpdateFilterLists(categoryName, cleanName, isActive, isNSFW, isBroken, hasUpdate);
                    _lastCacheUpdate = DateTime.UtcNow;
                    _cachedGameTag = gameTag;
                }

                Logger.LogInfo($"ModListManager: Upserted '{cleanName}' from {modDir}");
                return true;
            }
            catch (Exception ex)
            {
                Logger.LogError($"ModListManager: Failed to upsert mod from {modDir}", ex);
                return false;
            }
        }
    }
}
