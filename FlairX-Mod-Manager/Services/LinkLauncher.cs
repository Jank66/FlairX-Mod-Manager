using System;
using System.Diagnostics;
using System.Threading.Tasks;

namespace FlairX_Mod_Manager.Services
{
    /// <summary>
    /// Single place that decides where a link opens. GameBanana links may use the in-app
    /// browser (it shares the GameBanana session); every other link always opens in the
    /// system browser and never inside the app.
    /// </summary>
    public static class LinkLauncher
    {
        /// <summary>
        /// True for http(s) URLs on gamebanana.com or one of its subdomains. A substring check
        /// such as <c>url.Contains("gamebanana.com")</c> would also accept
        /// <c>https://evil.example/?gamebanana.com</c>.
        /// </summary>
        public static bool IsGameBananaUrl(string? url)
        {
            return Uri.TryCreate(url?.Trim(), UriKind.Absolute, out var uri) && IsGameBananaUri(uri);
        }

        public static bool IsGameBananaUri(Uri uri)
        {
            if (uri.Scheme != Uri.UriSchemeHttps && uri.Scheme != Uri.UriSchemeHttp)
                return false;

            var host = uri.Host;
            return host.Equals("gamebanana.com", StringComparison.OrdinalIgnoreCase) ||
                   host.EndsWith(".gamebanana.com", StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>
        /// Turns user/mod supplied text into an absolute http(s) URL. Text without a scheme gets
        /// "https://"; anything that is not http(s) afterwards (file:, ms-settings:, ...) is rejected.
        /// </summary>
        public static Uri? NormalizeWebUrl(string? url)
        {
            if (string.IsNullOrWhiteSpace(url))
                return null;

            var text = url.Trim();
            if (!text.Contains("://", StringComparison.Ordinal))
                text = "https://" + text;

            if (!Uri.TryCreate(text, UriKind.Absolute, out var uri))
                return null;

            return uri.Scheme == Uri.UriSchemeHttps || uri.Scheme == Uri.UriSchemeHttp ? uri : null;
        }

        /// <summary>
        /// Opens an http(s) link in the system browser.
        /// </summary>
        public static async Task<bool> OpenExternalAsync(string? url)
        {
            var uri = NormalizeWebUrl(url);
            if (uri == null)
            {
                Logger.LogWarning($"Refused to open a non-web link: {url}");
                return false;
            }

            try
            {
                if (await Windows.System.Launcher.LaunchUriAsync(uri))
                {
                    Logger.LogInfo($"Opened in system browser: {uri.AbsoluteUri}");
                    return true;
                }
            }
            catch (Exception ex)
            {
                Logger.LogWarning($"Launcher failed for {uri.AbsoluteUri}: {ex.Message}");
            }

            try
            {
                using (Process.Start(new ProcessStartInfo { FileName = uri.AbsoluteUri, UseShellExecute = true }))
                {
                }
                Logger.LogInfo($"Opened in system browser via shell: {uri.AbsoluteUri}");
                return true;
            }
            catch (Exception ex)
            {
                Logger.LogError($"Failed to open link: {uri.AbsoluteUri}", ex);
                return false;
            }
        }

        /// <summary>
        /// Opens a link from the app UI: GameBanana links in the in-app browser panel when it is
        /// available, everything else in the system browser.
        /// </summary>
        public static async Task OpenAsync(string? url, string title)
        {
            var uri = NormalizeWebUrl(url);
            if (uri == null)
            {
                Logger.LogWarning($"Refused to open a non-web link: {url}");
                return;
            }

            if (IsGameBananaUri(uri) &&
                Microsoft.UI.Xaml.Application.Current is App app && app.MainWindow is MainWindow mainWindow)
            {
                await mainWindow.ShowBrowserPanelAsync(uri.AbsoluteUri, title);
                return;
            }

            await OpenExternalAsync(uri.AbsoluteUri);
        }
    }
}
