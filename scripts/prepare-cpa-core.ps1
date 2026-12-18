# Development POC only: prepare the pinned Windows x64 CPA core; never start it.
# The upstream MIT license is kept beside the executable.
[CmdletBinding()]
param(
    [string]$OutputDirectory = (Join-Path ([System.IO.Path]::GetTempPath()) 'agent-party-cpa-8.1.29')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$version = '8.1.29'
$archiveName = "CLIProxyAPI_${version}_windows_amd64.zip"
$archiveUrl = "https://github.com/router-for-me/CLIProxyAPI/releases/download/v$version/$archiveName"
$archiveSha256 = '31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e'

if ($env:OS -ne 'Windows_NT' -or
    [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne
        [System.Runtime.InteropServices.Architecture]::X64) {
    throw 'This preparation script supports Windows x64 only.'
}
if ([string]::IsNullOrWhiteSpace($OutputDirectory)) {
    throw 'OutputDirectory must not be empty.'
}
$outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $outputRoot) {
    $existingRoot = Get-Item -LiteralPath $outputRoot -Force
    if (-not $existingRoot.PSIsContainer -or
        ($existingRoot.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
        throw 'OutputDirectory must be a regular directory, not a file or directory link.'
    }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$temporaryRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\', '/')
$stagingRoot = Join-Path $temporaryRoot ('agent-party-cpa-prepare-' + [guid]::NewGuid().ToString('N'))
[System.IO.Directory]::CreateDirectory($stagingRoot) | Out-Null
try {
    $archivePath = Join-Path $stagingRoot $archiveName
    Invoke-WebRequest -Uri $archiveUrl -OutFile $archivePath -UseBasicParsing -TimeoutSec 180
    $actualHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash
    if ($actualHash -ine $archiveSha256) {
        throw "CPA archive SHA-256 mismatch. Expected $archiveSha256; received $actualHash."
    }

    $allowedEntries = @('cli-proxy-api.exe', 'LICENSE', 'config.example.yaml', 'README.md', 'README_CN.md')
    $installNames = @('LICENSE', 'cli-proxy-api.exe')
    $zip = [System.IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        $entries = @{}
        foreach ($entry in $zip.Entries) {
            # This pinned release is flat. Reject unknown paths and duplicate names.
            if ($allowedEntries -cnotcontains $entry.FullName -or $entries.ContainsKey($entry.FullName)) {
                throw "Unexpected CPA archive entry: $($entry.FullName)"
            }
            $entries[$entry.FullName] = $entry
        }
        foreach ($name in $installNames) {
            if (-not $entries.ContainsKey($name) -or $entries[$name].Length -le 0) {
                throw "CPA archive is missing a non-empty $name."
            }
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile(
                $entries[$name], (Join-Path $stagingRoot $name))
        }
    } finally {
        $zip.Dispose()
    }

    # Check every destination before writing either file. Existing differing data is never replaced.
    $missingNames = @()
    foreach ($name in $installNames) {
        $destination = Join-Path $outputRoot $name
        if (Test-Path -LiteralPath $destination) {
            $existing = Get-Item -LiteralPath $destination -Force
            if ($existing.PSIsContainer -or
                ($existing.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
                throw "Destination must be a regular file: $destination"
            }
            $existingHash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash
            $stagedHash = (Get-FileHash -LiteralPath (Join-Path $stagingRoot $name) -Algorithm SHA256).Hash
            if ($existingHash -ne $stagedHash) {
                throw "Existing file differs from CPA $version; choose another OutputDirectory: $destination"
            }
        } else {
            $missingNames += $name
        }
    }

    [System.IO.Directory]::CreateDirectory($outputRoot) | Out-Null
    foreach ($name in $missingNames) {
        # overwrite=false also protects a file created after the preflight check.
        [System.IO.File]::Copy((Join-Path $stagingRoot $name), (Join-Path $outputRoot $name), $false)
    }
    [pscustomobject]@{
        Executable = Join-Path $outputRoot 'cli-proxy-api.exe'
        Version = $version
        ArchiveSha256 = $archiveSha256
    }
} finally {
    # Delete only our generated staging directory, after checking its absolute parent.
    $resolvedStaging = [System.IO.Path]::GetFullPath($stagingRoot)
    if ([System.IO.Path]::GetDirectoryName($resolvedStaging) -ine $temporaryRoot -or
        [System.IO.Path]::GetFileName($resolvedStaging) -notmatch '^agent-party-cpa-prepare-[0-9a-f]{32}$') {
        throw 'Refusing to clean a staging directory outside the temporary root.'
    }
    Remove-Item -LiteralPath $resolvedStaging -Recurse -Force
}
