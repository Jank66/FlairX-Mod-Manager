using System;
using System.IO;
using System.Threading;

namespace FlairX_Mod_Manager.Services
{
    /// <summary>
    /// Shared file-system helpers used by installers, importers and updaters.
    /// </summary>
    public static class FileTreeHelper
    {
        /// <summary>
        /// Recursively copies a directory tree, overwriting existing files.
        /// Supports cancellation between files and directories.
        /// </summary>
        public static void CopyDirectory(string sourceDir, string destDir, CancellationToken cancellationToken = default)
        {
            cancellationToken.ThrowIfCancellationRequested();
            Directory.CreateDirectory(destDir);

            foreach (var file in Directory.GetFiles(sourceDir))
            {
                cancellationToken.ThrowIfCancellationRequested();
                File.Copy(file, Path.Combine(destDir, Path.GetFileName(file)), overwrite: true);
            }

            foreach (var dir in Directory.GetDirectories(sourceDir))
            {
                cancellationToken.ThrowIfCancellationRequested();
                CopyDirectory(dir, Path.Combine(destDir, Path.GetFileName(dir)), cancellationToken);
            }
        }
    }
}
