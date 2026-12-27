# M6.1607: refuses a Windows program file that loads a library not in packaging/windows/system-libraries.txt (every
# one there is part of Windows 10 and 11, the N editions too). package.ps1 runs it on the programs it packages and on
# those in the installer it built:
#
#   ./packaging/windows/check-imports.ps1 -Path target/release/disccraft.exe, target/release/disccraft-cli.exe
#
# A library loaded as the program starts (its import table) must be in [start]; one loaded when first called (its
# delay-load import table, the linker's /DELAYLOAD) in [start] or [when-called]. -DynamicCrt also lets through the C
# runtime of a build without the target feature crt-static ([dynamic-crt]: the developers' builds); a release has none
# of it. Up to 0.1.0-alpha.30 the programs loaded VCRUNTIME140.dll, VCRUNTIME140_1.dll and mfplat.dll as they started,
# and did not start on a PC without them.
param(
    [Parameter(Mandatory = $true)][string[]]$Path,
    [switch]$DynamicCrt
)
$ErrorActionPreference = 'Stop'

# The names of each section of the list.
function Read-LibraryList {
    $list = @{}
    $section = ''
    foreach ($line in Get-Content -Encoding UTF8 (Join-Path $PSScriptRoot 'system-libraries.txt')) {
        $line = $line.Trim()
        if ($line -eq '' -or $line.StartsWith('#')) { continue }
        if ($line -match '^\[(.+)\]$') {
            $section = $Matches[1]
            $list[$section] = @()
        } elseif ($section -ne '') {
            $list[$section] += $line
        }
    }
    return $list
}

# Whether $name is one of $names (any case; a name ending in * stands for every name that starts so: -like).
function Test-Listed([string]$name, [string[]]$names) {
    foreach ($listed in $names) {
        if ($name -like $listed) { return $true }
    }
    return $false
}

# The libraries the program file $file names: @{ Start = ...; WhenCalled = ... } (Microsoft's "PE Format": the optional
# header's import table, data directory 1, and delay-load import table, 13).
function Get-Imports([string]$file) {
    $bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $file).Path)
    $u16 = { param($at) [System.BitConverter]::ToUInt16($bytes, $at) }
    $u32 = { param($at) [System.BitConverter]::ToUInt32($bytes, $at) }
    $pe = & $u32 0x3c
    if ($pe + 4 -gt $bytes.Length -or [System.Text.Encoding]::ASCII.GetString($bytes, $pe, 4) -ne "PE`0`0") {
        throw "$file is not a Windows program file"
    }
    $count = & $u16 ($pe + 6)
    $optional = $pe + 24
    $directories = switch (& $u16 $optional) {
        0x10b { $optional + 96 }
        0x20b { $optional + 112 }
        default { throw "$file has an optional header of an unknown kind" }
    }
    $first = $optional + (& $u16 ($pe + 20))
    $sections = foreach ($index in 0..($count - 1)) {
        $at = $first + 40 * $index
        [pscustomobject]@{
            Address = & $u32 ($at + 12); Size = & $u32 ($at + 8); Raw = & $u32 ($at + 16); Place = & $u32 ($at + 20)
        }
    }
    $place = {
        param($rva)
        foreach ($section in $sections) {
            $end = $section.Address + [Math]::Max($section.Size, $section.Raw)
            if ($rva -ge $section.Address -and $rva -lt $end) { return $rva - $section.Address + $section.Place }
        }
        throw "$file has an address outside its sections"
    }
    $names = {
        param($directory, $size, $nameAt)
        $rva = & $u32 ($directories + 8 * $directory)
        if ($rva -eq 0) { return @() }
        $at = & $place $rva
        $found = @()
        while ($true) {
            $nameRva = & $u32 ($at + $nameAt)
            if ($nameRva -eq 0) { break }
            $start = & $place $nameRva
            $end = [Array]::IndexOf($bytes, [byte]0, [int]$start)
            $found += [System.Text.Encoding]::ASCII.GetString($bytes, $start, $end - $start)
            $at += $size
            if ($found.Count -gt 4096) { throw "$file has an import table with no end" }
        }
        return $found
    }
    return @{ Start = @(& $names 1 20 12); WhenCalled = @(& $names 13 32 4) }
}

$list = Read-LibraryList
$start = $list['start']
if ($DynamicCrt) { $start += $list['dynamic-crt'] }
$called = $start + $list['when-called']
$refused = @()
foreach ($file in $Path) {
    $imports = Get-Imports $file
    # M6.1609: every program Rust builds for Windows loads kernel32.dll as it starts. Without it the table was not read
    # (one with no libraries passed, as one that loads only what is allowed).
    if (-not ($imports.Start | Where-Object { $_ -eq 'kernel32.dll' })) {
        throw "${file}: no kernel32.dll as it starts: its import table was not read"
    }
    foreach ($name in $imports.Start) {
        if (-not (Test-Listed $name $start)) { $refused += "${file}: $name (as it starts)" }
    }
    foreach ($name in $imports.WhenCalled) {
        if (-not (Test-Listed $name $called)) { $refused += "${file}: $name (when first called)" }
    }
    $later = if ($imports.WhenCalled.Count -gt 0) { $imports.WhenCalled -join ', ' } else { 'none' }
    Write-Host "${file}: $($imports.Start.Count) libraries as it starts; when first called: $later"
}
if ($refused.Count -gt 0) {
    throw ("libraries that are not part of every Windows 10 and 11 (packaging/windows/system-libraries.txt; a " +
        "release is built with the target feature crt-static):`n" + ($refused -join "`n"))
}
