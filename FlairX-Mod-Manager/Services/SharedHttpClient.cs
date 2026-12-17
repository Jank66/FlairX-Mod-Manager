using System;
using System.Net;
using System.Net.Http;

namespace FlairX_Mod_Manager.Services
{
    /// <summary>
    /// One HttpClient for simple one-off requests (GameBanana API lookups, preview images,
    /// Starter Pack downloads). Creating a new HttpClient per call opens a new connection
    /// every time and can exhaust sockets under load.
    /// </summary>
    /// <remarks>
    /// Requests that need the GameBanana session or Cloudflare User-Agent keep using
    /// <see cref="GameBananaService"/>'s own client.
    /// </remarks>
    public static class SharedHttpClient
    {
        public static HttpClient Instance { get; } = Create();

        private static HttpClient Create()
        {
            var handler = new SocketsHttpHandler
            {
                AutomaticDecompression = DecompressionMethods.All,
                // Recycle connections so DNS changes are picked up in long sessions.
                PooledConnectionLifetime = TimeSpan.FromMinutes(10)
            };

            var client = new HttpClient(handler)
            {
                Timeout = TimeSpan.FromSeconds(100)
            };
            client.DefaultRequestHeaders.UserAgent.ParseAdd(
                $"Mozilla/5.0 (Windows NT 10.0; Win64; x64) FlairX-Mod-Manager/{AppConstants.APP_VERSION}");
            return client;
        }
    }
}
