# Embed the project icon in a staged Windows build, including MinGW builds
# without a separate resource compiler. Leave Cargo's own output untouched.
param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Windows is required to package the Windows icon.' }
if (!('MOneIconResources' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;

public static class MOneIconResources {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr BeginUpdateResource(string file, bool discardExisting);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr id,
        ushort language, byte[] data, uint length);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool EndUpdateResource(IntPtr update, bool discard);

    static void Put(IntPtr update, int type, int id, byte[] bytes) {
        if (!UpdateResource(update, (IntPtr)type, (IntPtr)id, 0, bytes, (uint)bytes.Length))
            throw new Win32Exception();
    }

    public static void Embed(string file, byte[] ico) {
        int count = BitConverter.ToUInt16(ico, 4);
        if (BitConverter.ToUInt32(ico, 0) != 0x10000 || count == 0 || count > 32)
            throw new InvalidDataException("Expected a multi-resolution ICO");
        IntPtr update = BeginUpdateResource(file, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool complete = false;
        try {
            // RT_GROUP_ICON uses 16-bit resource IDs in place of ICO file offsets.
            byte[] group = new byte[6 + 14 * count];
            Array.Copy(ico, group, 6);
            for (int i = 0; i < count; ++i) {
                int entry = 6 + i * 16;
                int length = BitConverter.ToInt32(ico, entry + 8);
                int offset = BitConverter.ToInt32(ico, entry + 12);
                if (length <= 0 || length > ico.Length || offset < 6 + count * 16 || offset > ico.Length - length)
                    throw new InvalidDataException("Invalid icon frame");
                byte[] image = new byte[length];
                Array.Copy(ico, offset, image, 0, length);
                Put(update, 3, i + 1, image);
                Array.Copy(ico, entry, group, 6 + i * 14, 12);
                group[6 + i * 14 + 12] = (byte)(i + 1);
            }
            Put(update, 14, 1, group);
            complete = true;
        } finally {
            if (!EndUpdateResource(update, !complete) && complete) throw new Win32Exception();
        }
    }
}
'@
}
$icon = Join-Path $PSScriptRoot '../assets/mOne.ico'
[MOneIconResources]::Embed((Resolve-Path -LiteralPath $Executable).Path, [IO.File]::ReadAllBytes($icon))
