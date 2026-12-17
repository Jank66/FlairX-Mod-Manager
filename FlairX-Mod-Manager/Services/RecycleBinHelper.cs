using System;
using System.IO;
using System.Runtime.InteropServices;

namespace FlairX_Mod_Manager.Services
{
    /// <summary>
    /// Single implementation of "delete with Undo" used by the optimizer (silent, falls
    /// back to permanent delete), the mod grid and category deletion (interactive; reports failure).
    /// </summary>
    public static class RecycleBinHelper
    {
        private const uint FO_DELETE = 0x0003;
        private const ushort FOF_ALLOWUNDO = 0x0040;
        private const ushort FOF_NOCONFIRMATION = 0x0010;
        private const ushort FOF_SILENT = 0x0004;
        private const ushort FOF_NOERRORUI = 0x0400;

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct SHFILEOPSTRUCT
        {
            public IntPtr hwnd;
            public uint wFunc;
            public string pFrom;
            public string? pTo;
            public ushort fFlags;
            [MarshalAs(UnmanagedType.Bool)]
            public bool fAnyOperationsAborted;
            public IntPtr hNameMappings;
            public string? lpszProgressTitle;
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern int SHFileOperation(ref SHFILEOPSTRUCT lpFileOp);

        /// <summary>
        /// Moves a file or a folder (with its contents) to the Recycle Bin.
        /// </summary>
        /// <returns>
        /// <c>true</c> when the item was recycled (or permanently deleted through the fallback);
        /// <c>false</c> when the user cancelled the shell progress dialog.
        /// </returns>
        /// <exception cref="IOException">The shell could not recycle the item and
        /// <paramref name="fallbackToDelete"/> is <c>false</c>.</exception>
        public static bool MoveToRecycleBin(string path, bool silent = true, bool fallbackToDelete = true)
        {
            // SHFileOperation requires fully qualified paths; a relative path (".\XXMI\...")
            // would be resolved against the process working directory.
            var fullPath = Path.GetFullPath(path)
                .TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);

            var flags = (ushort)(FOF_ALLOWUNDO | FOF_NOCONFIRMATION);
            if (silent)
            {
                flags |= FOF_SILENT | FOF_NOERRORUI;
            }

            var shf = new SHFILEOPSTRUCT
            {
                wFunc = FO_DELETE,
                pFrom = fullPath + '\0' + '\0',
                fFlags = flags
            };

            int result = SHFileOperation(ref shf);
            if (result == 0 && shf.fAnyOperationsAborted)
            {
                Logger.LogInfo($"Recycle bin operation cancelled by the user: {Path.GetFileName(fullPath)}");
                return false;
            }

            if (result == 0 && !File.Exists(fullPath) && !Directory.Exists(fullPath))
            {
                Logger.LogInfo($"Moved to recycle bin: {Path.GetFileName(fullPath)}");
                return true;
            }

            if (fallbackToDelete)
            {
                Logger.LogWarning($"Failed to move to recycle bin (error 0x{result:X}), deleting permanently: {fullPath}");
                if (Directory.Exists(fullPath))
                {
                    Directory.Delete(fullPath, recursive: true);
                }
                else if (File.Exists(fullPath))
                {
                    File.Delete(fullPath);
                }
                return true;
            }

            throw new IOException($"Failed to move to recycle bin. Error code: 0x{result:X}");
        }
    }
}
