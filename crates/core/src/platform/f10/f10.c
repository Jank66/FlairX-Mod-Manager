/* Presses keys for the game, from inside of its Wine prefix. What Wine takes
 * for the keyboard cannot be reached from a program of Linux, whatever the
 * desktop is. The same as in `platform/windows.rs`, but held for longer: Wine
 * keeps the state of the keyboard for up to 50 ms.
 *
 * Without arguments it is F10, three times. With the numbers of keys, such as
 * `f10.exe A2 A0 26`, they go down in that order, once, and up again.
 *
 * x86_64-w64-mingw32-gcc -Os -s -nostdlib -ffreestanding -mwindows -e start \
 *     -Wl,--no-insert-timestamp -o f10.exe f10.c -luser32 -lkernel32
 */
#include <windows.h>

/* Those that share their place with the keys of the number pad. */
static int is_extended(WORD k)
{
    return (k >= VK_PRIOR && k <= VK_DOWN) || k == VK_INSERT || k == VK_DELETE || k == VK_DIVIDE || k == VK_NUMLOCK
        || k == VK_RCONTROL || k == VK_RMENU;
}

static UINT press(WORD key, DWORD flags)
{
    INPUT i;
    i.type = INPUT_KEYBOARD;
    i.ki.wVk = key;
    i.ki.wScan = (WORD)MapVirtualKeyW(key, MAPVK_VK_TO_VSC);
    i.ki.dwFlags = flags | (is_extended(key) ? KEYEVENTF_EXTENDEDKEY : 0);
    i.ki.time = 0;
    i.ki.dwExtraInfo = 0;
    return SendInput(1, &i, sizeof i);
}

void start(void)
{
    WORD keys[8];
    UINT sent = 0;
    int n = 0, i, times = 1;
    const WCHAR *c = GetCommandLineW();
    WCHAR end = *c == '"' ? '"' : ' ';

    /* Past the name of the program. */
    for (c += end == '"'; *c && *c != end; c++)
        ;
    if (*c)
        c++;
    while (*c && n < 8) {
        WORD k = 0;
        for (; *c == ' '; c++)
            ;
        for (; *c && *c != ' '; c++)
            k = k * 16 + (*c <= '9' ? *c - '0' : (*c | 32) - 'a' + 10);
        if (k)
            keys[n++] = k;
    }
    if (!n) {
        keys[n++] = VK_F10;
        times = 3;
    }
    for (i = 0; i < times; i++) {
        int k;
        if (i)
            Sleep(150);
        for (k = 0; k < n; k++)
            sent += press(keys[k], 0);
        Sleep(times == 1 ? 150 : 100);
        for (k = n - 1; k >= 0; k--)
            sent += press(keys[k], KEYEVENTF_KEYUP);
    }
    ExitProcess(sent == (UINT)(2 * n * times) ? 0 : 1);
}
