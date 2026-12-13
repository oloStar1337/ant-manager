# Вшивает images\icon.ico в собранный exe (ресурсы RT_ICON + RT_GROUP_ICON).
# Нужен, потому что winres в build.rs без MinGW (windres) иконку не добавляет.
param(
    [string]$Exe = "$PSScriptRoot\..\target\release\AntManager.exe",
    [string]$Ico = "$PSScriptRoot\..\images\icon.ico"
)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ResWriter {
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool EndUpdateResource(IntPtr h, bool discard);
}
"@

$Exe = (Resolve-Path $Exe).Path
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $Ico).Path)
$count = [BitConverter]::ToUInt16($bytes, 4)

$h = [ResWriter]::BeginUpdateResource($Exe, $false)
if ($h -eq [IntPtr]::Zero) { throw "BeginUpdateResource: ошибка $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }

$group = New-Object System.IO.MemoryStream
$gw = New-Object System.IO.BinaryWriter($group)
$gw.Write([uint16]0); $gw.Write([uint16]1); $gw.Write([uint16]$count)
for ($i = 0; $i -lt $count; $i++) {
    $e = 6 + 16 * $i
    $size = [BitConverter]::ToUInt32($bytes, $e + 8)
    $offset = [BitConverter]::ToUInt32($bytes, $e + 12)
    $data = New-Object byte[] $size
    [Array]::Copy($bytes, $offset, $data, 0, $size)
    $id = $i + 1
    if (-not [ResWriter]::UpdateResource($h, [IntPtr]3, [IntPtr]$id, 0, $data, $size)) {
        [ResWriter]::EndUpdateResource($h, $true) | Out-Null
        throw "UpdateResource RT_ICON: ошибка $([Runtime.InteropServices.Marshal]::GetLastWin32Error())"
    }
    $gw.Write($bytes, $e, 12)      # ширина, высота, цвета, резерв, плоскости, бит/пиксель, размер
    $gw.Write([uint16]$id)
}
$gw.Flush()
$g = $group.ToArray()
if (-not [ResWriter]::UpdateResource($h, [IntPtr]14, [IntPtr]1, 0, $g, [uint32]$g.Length)) {
    [ResWriter]::EndUpdateResource($h, $true) | Out-Null
    throw "UpdateResource RT_GROUP_ICON: ошибка $([Runtime.InteropServices.Marshal]::GetLastWin32Error())"
}
if (-not [ResWriter]::EndUpdateResource($h, $false)) {
    throw "EndUpdateResource: ошибка $([Runtime.InteropServices.Marshal]::GetLastWin32Error())"
}
"Иконка вшита: $Exe ($count размеров)"
