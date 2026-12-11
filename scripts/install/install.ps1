[CmdletBinding()]
param(
    [string]$Version = $(if ($env:ACPC_VERSION) { $env:ACPC_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:ACPC_INSTALL_DIR) { $env:ACPC_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "acpc\bin" }),
    [switch]$ModifyPath,
    [switch]$NoModifyPath,
    [switch]$NonInteractive,
    [switch]$Yes,
    [string]$ReleaseApiUrl = $(if ($env:ACPC_RELEASE_API_URL) { $env:ACPC_RELEASE_API_URL } else { "https://api.github.com/repos/Junxiao-Liao/acpc/releases" }),
    [string]$ReleaseDownloadUrl = $(if ($env:ACPC_RELEASE_DOWNLOAD_URL) { $env:ACPC_RELEASE_DOWNLOAD_URL } else { "https://github.com/Junxiao-Liao/acpc/releases/download" })
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

if ($ModifyPath -and $NoModifyPath) {
    throw "Cannot specify both -ModifyPath and -NoModifyPath."
}

$isNonInteractive = $NonInteractive.IsPresent -or $Yes.IsPresent -or ($env:ACPC_NON_INTERACTIVE -eq "1")

function Assert-ValidTag {
    param([string]$TagValue)
    if ([string]::IsNullOrWhiteSpace($TagValue) -or ($TagValue -notmatch '^[0-9A-Za-z][0-9A-Za-z._-]*$') -or $TagValue.Contains('..')) {
        throw "Invalid release tag: '$TagValue'"
    }
}

function Assert-AllowedUrl {
    param([string]$Url)
    $uri = $null
    if (-not [System.Uri]::TryCreate($Url, [System.UriKind]::Absolute, [ref]$uri)) {
        throw "Invalid URL: '$Url'"
    }
    if ($uri.Scheme -eq "https") {
        return
    }
    if ($uri.Scheme -eq "http" -and ($uri.Host -eq "127.0.0.1" -or $uri.Host -eq "localhost" -or $uri.Host -eq "::1" -or $uri.Host -eq "[::1]")) {
        return
    }
    throw "Refusing insecure URL '$Url' (HTTPS is required)"
}

function Resolve-ReleaseTag {
    param([string]$Requested)
    if ([string]::IsNullOrWhiteSpace($Requested) -or $Requested -eq "latest") {
        $latestUrl = "$ReleaseApiUrl/latest"
        Assert-AllowedUrl -Url $latestUrl
        $headers = @{
            "Accept"     = "application/vnd.github+json"
            "User-Agent" = "acpc-installer"
        }
        $meta = Invoke-RestMethod -Uri $latestUrl -Headers $headers
        if ([string]::IsNullOrWhiteSpace($meta.tag_name)) {
            throw "Could not determine latest release tag from $latestUrl"
        }
        $resolved = [string]$meta.tag_name
        Assert-ValidTag -TagValue $resolved
        return $resolved
    }
    $trimmed = $Requested.Trim()
    Assert-ValidTag -TagValue $trimmed
    return $trimmed
}

function Assert-Checksum {
    param(
        [string]$SumsPath,
        [string]$AssetName,
        [string]$ArchivePath
    )
    $expected = $null
    foreach ($line in Get-Content -LiteralPath $SumsPath) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?\.?/?(.+?)\s*$') {
            if ($Matches[2] -eq $AssetName) {
                $expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if ([string]::IsNullOrWhiteSpace($expected)) {
        throw "Checksum entry for $AssetName not found in SHA256SUMS.txt"
    }
    $actual = (Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "Checksum mismatch for $AssetName (expected $expected, got $actual)"
    }
}

$arch = $env:PROCESSOR_ARCHITECTURE
if ($arch -ne "AMD64") {
    throw "Unsupported Windows architecture: $arch (only x86_64/AMD64 is published)"
}
$target = "x86_64-pc-windows-msvc"
$asset = "acpc-$target.zip"

$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("acpc-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

try {
    Write-Host "[1/4] Resolving release ($Version)..."
    $tag = Resolve-ReleaseTag -Requested $Version

    $archiveUrl = "$ReleaseDownloadUrl/$tag/$asset"
    $sumsUrl = "$ReleaseDownloadUrl/$tag/SHA256SUMS.txt"
    Assert-AllowedUrl -Url $archiveUrl
    Assert-AllowedUrl -Url $sumsUrl

    $archivePath = Join-Path $tmpDir $asset
    $sumsPath = Join-Path $tmpDir "SHA256SUMS.txt"
    $headers = @{ "User-Agent" = "acpc-installer" }

    Write-Host "[2/4] Downloading acpc $tag ($target)..."
    Invoke-WebRequest -Uri $archiveUrl -Headers $headers -OutFile $archivePath
    Invoke-WebRequest -Uri $sumsUrl -Headers $headers -OutFile $sumsPath

    Write-Host "[3/4] Verifying SHA-256 checksum..."
    Assert-Checksum -SumsPath $sumsPath -AssetName $asset -ArchivePath $archivePath

    Write-Host "[4/4] Installing to $InstallDir..."
    $extractDir = Join-Path $tmpDir "extract"
    Expand-Archive -LiteralPath $archivePath -DestinationPath $extractDir -Force
    $extractedBin = Join-Path $extractDir "acpc.exe"
    if (-not (Test-Path -LiteralPath $extractedBin)) {
        throw "Release archive did not contain acpc.exe"
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $destBin = Join-Path $InstallDir "acpc.exe"
    Copy-Item -LiteralPath $extractedBin -Destination $destBin -Force

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $segments = if ($userPath) { $userPath.Split(";") | Where-Object { $_ } } else { @() }
    $inPath = $segments | Where-Object { $_.TrimEnd("\") -ieq $InstallDir.TrimEnd("\") }
    if (-not $inPath -and -not $NoModifyPath) {
        $shouldAdd = $ModifyPath.IsPresent
        if (-not $shouldAdd -and -not $isNonInteractive) {
            $reply = Read-Host "Add $InstallDir to your user PATH? [y/N]"
            $shouldAdd = $reply -match '^(y|yes)$'
        }
        if ($shouldAdd) {
            $newPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $InstallDir } else { "$userPath;$InstallDir" }
            [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
            Write-Host "Updated user PATH. Open a new terminal to run acpc."
        } else {
            Write-Host "Add $InstallDir to your PATH to run acpc."
        }
    }

    Write-Host "Installed acpc $tag to $destBin"
} finally {
    if (Test-Path -LiteralPath $tmpDir) {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
