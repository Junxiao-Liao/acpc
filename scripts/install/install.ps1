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
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
if (-not ([System.Management.Automation.PSTypeName]"System.Net.Http.HttpClient").Type) {
    Add-Type -AssemblyName System.Net.Http
}

if ($ModifyPath -and $NoModifyPath) {
    throw "Cannot specify both -ModifyPath and -NoModifyPath."
}

$isNonInteractive = $NonInteractive.IsPresent -or $Yes.IsPresent -or ($env:ACPC_NON_INTERACTIVE -eq "1")
$showInteractiveProgress = (-not $isNonInteractive) -and ([Console]::IsOutputRedirected -eq $false) -and ([Console]::IsErrorRedirected -eq $false) -and ($null -eq $env:NO_COLOR)
$script:InstallProgressLength = 0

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

function Format-InstallByteCount {
    param([double]$Bytes)
    if ($Bytes -lt 1024) {
        return ("{0} B" -f [int64]$Bytes)
    }
    $units = @("KB", "MB", "GB", "TB")
    $value = [double]$Bytes
    $unitIndex = -1
    while ($value -ge 1024 -and $unitIndex -lt ($units.Count - 1)) {
        $value /= 1024
        $unitIndex += 1
    }
    return ("{0:N1} {1}" -f $value, $units[$unitIndex])
}

function Write-InstallProgressLine {
    param([string]$Line)
    $width = 80
    try {
        $width = [Console]::WindowWidth
    } catch {
    }
    $availableWidth = [Math]::Max(20, $width - 1)
    $output = $Line
    if ($output.Length -gt $availableWidth) {
        $output = $output.Substring(0, $availableWidth)
    }
    $padding = [Math]::Max(0, $script:InstallProgressLength - $output.Length)
    [Console]::Error.Write("`r" + $output + (" " * $padding))
    $script:InstallProgressLength = $output.Length
}

function Write-InstallDownloadProgress {
    param(
        [string]$Label,
        [int64]$DownloadedBytes,
        [object]$TotalBytes,
        [double]$ElapsedSeconds
    )
    $width = 80
    try {
        $width = [Console]::WindowWidth
    } catch {
    }
    $availableWidth = [Math]::Max(20, $width - 1)
    $rateText = "0 B/s"
    if ($ElapsedSeconds -gt 0) {
        $rateText = (Format-InstallByteCount -Bytes ($DownloadedBytes / $ElapsedSeconds)) + "/s"
    }
    $downloadedText = Format-InstallByteCount -Bytes $DownloadedBytes
    $hasTotal = $false
    $totalValue = 0L
    if ($null -ne $TotalBytes) {
        try {
            $totalValue = [int64]$TotalBytes
            $hasTotal = $totalValue -gt 0
        } catch {
            $hasTotal = $false
        }
    }
    if ($hasTotal) {
        $fraction = [Math]::Min(1.0, [double]$DownloadedBytes / [double]$totalValue)
        $percent = [int][Math]::Floor($fraction * 100)
        $totalText = Format-InstallByteCount -Bytes $totalValue
        $details = @(
            "$($percent)% $downloadedText / $totalText ($rateText)",
            "$($percent)% $downloadedText / $totalText",
            "$($percent)%"
        )
    } else {
        $fraction = 0.0
        $spinnerFrames = @("|", "/", "-", "\")
        $spinner = $spinnerFrames[[int][Math]::Floor($ElapsedSeconds * 10) % $spinnerFrames.Count]
        $details = @(
            "$spinner $downloadedText ($rateText)",
            "$spinner $downloadedText",
            "$downloadedText"
        )
    }
    foreach ($detail in $details) {
        if ($hasTotal) {
            $barAvailable = $availableWidth - $Label.Length - $detail.Length - 5
            if ($barAvailable -ge 8) {
                $barWidth = [Math]::Min(20, $barAvailable)
                $filled = [int][Math]::Floor($fraction * $barWidth)
                $filled = [Math]::Max(0, [Math]::Min($barWidth, $filled))
                $bar = ("#" * $filled) + ("-" * ($barWidth - $filled))
                Write-InstallProgressLine -Line "$Label [$bar] $detail"
                return
            }
        }
        $plain = "$Label $detail"
        if ($plain.Length -le $availableWidth) {
            Write-InstallProgressLine -Line $plain
            return
        }
    }
    Write-InstallProgressLine -Line $Label
}

function Save-FileWithProgress {
    param(
        [string]$Url,
        [string]$Destination,
        [string]$Label,
        [bool]$ShowProgress
    )
    Assert-AllowedUrl -Url $Url
    $client = [System.Net.Http.HttpClient]::new()
    $response = $null
    $inputStream = $null
    $fileStream = $null
    try {
        $client.DefaultRequestHeaders.UserAgent.ParseAdd("acpc-installer")
        $response = $client.GetAsync($Url, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
        if (-not $response.IsSuccessStatusCode) {
            throw "Download failed ($Url): HTTP $([int]$response.StatusCode)"
        }
        $totalBytes = $response.Content.Headers.ContentLength
        $inputStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
        $fileStream = [System.IO.File]::Create($Destination)
        $buffer = New-Object byte[] 65536
        $downloaded = 0L
        $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
        $lastProgressAt = -1.0
        while (($read = $inputStream.ReadAsync($buffer, 0, $buffer.Length).GetAwaiter().GetResult()) -gt 0) {
            $fileStream.Write($buffer, 0, $read)
            $downloaded += $read
            $elapsedSeconds = $stopwatch.Elapsed.TotalSeconds
            if ($ShowProgress -and ($elapsedSeconds - $lastProgressAt -ge 0.05)) {
                Write-InstallDownloadProgress -Label $Label -DownloadedBytes $downloaded -TotalBytes $totalBytes -ElapsedSeconds $elapsedSeconds
                $lastProgressAt = $elapsedSeconds
            }
        }
        if ($ShowProgress -and $script:InstallProgressLength -gt 0) {
            Write-InstallDownloadProgress -Label $Label -DownloadedBytes $downloaded -TotalBytes $totalBytes -ElapsedSeconds $stopwatch.Elapsed.TotalSeconds
            [Console]::Error.WriteLine()
            $script:InstallProgressLength = 0
        }
    } finally {
        if ($null -ne $fileStream) {
            $fileStream.Dispose()
        }
        if ($null -ne $inputStream) {
            $inputStream.Dispose()
        }
        if ($null -ne $response) {
            $response.Dispose()
        }
        $client.Dispose()
        if ($ShowProgress -and $script:InstallProgressLength -gt 0) {
            [Console]::Error.WriteLine()
            $script:InstallProgressLength = 0
        }
    }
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

    Write-Host "[2/4] Downloading acpc $tag ($target)..."
    Save-FileWithProgress -Url $archiveUrl -Destination $archivePath -Label "Downloading acpc" -ShowProgress $showInteractiveProgress
    Save-FileWithProgress -Url $sumsUrl -Destination $sumsPath -Label "Downloading checksums" -ShowProgress $false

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

    $userEnvironment = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Environment")
    $userPath = [string]$userEnvironment.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $segments = if ($userPath) { $userPath.Split(";") | Where-Object { $_ } } else { @() }
    $inPath = $segments | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd("\") -ieq $InstallDir.TrimEnd("\") }
    if (-not $inPath -and -not $NoModifyPath) {
        $shouldAdd = $ModifyPath.IsPresent
        if (-not $shouldAdd -and -not $isNonInteractive) {
            $reply = Read-Host "Add $InstallDir to your user PATH? [y/N]"
            $shouldAdd = $reply -match '^(y|yes)$'
        }
        if ($shouldAdd) {
            $pathKind = if ($userEnvironment.GetValueNames() -contains "Path") { $userEnvironment.GetValueKind("Path") } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
            $newPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $InstallDir } else { "$($userPath.TrimEnd(';'));$InstallDir" }
            $userEnvironment.SetValue("Path", $newPath, $pathKind)
            [Environment]::SetEnvironmentVariable("ACPC_PATH_CHANGED", $null, "User")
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
