[CmdletBinding()]
param(
    [string]$Wix = 'wix',
    [ValidateSet('x64', 'arm64')]
    [string]$Architecture = 'x64',
    [string]$OutputDirectory,
    [string]$Binary
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'target/packages' }
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ($Binary) { $Binary = (Resolve-Path -LiteralPath $Binary).Path }
if (Test-Path -LiteralPath $Wix -PathType Leaf) { $Wix = (Resolve-Path -LiteralPath $Wix).Path }

Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --locked --offline --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
    $project = $metadata | ConvertFrom-Json
    $version = ($project.packages | Where-Object Name -eq 'ai-translator').version
    if ($version -notmatch '^[0-9]+.[0-9]+.[0-9]+$') { throw 'MSI requires a three-part release version' }
    if (-not $Binary) {
        $target = if ($Architecture -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
        cargo build --release --locked --target $target
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
        $Binary = Join-Path $project.target_directory "$target/release/ai-translator.exe"
    }
    if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) { throw "Missing release executable $Binary" }
    [IO.Directory]::CreateDirectory($output) | Out-Null
    $msi = Join-Path $output "ai-translator-$version-windows-$Architecture.msi"
    $source = Join-Path $PSScriptRoot 'windows/Product.wxs'
    & $Wix build -arch $Architecture -d "Binary=$Binary" -d "Version=$version" -out $msi $source
    if ($LASTEXITCODE -ne 0) { throw 'WiX build failed' }
    Write-Output $msi
} finally {
    Pop-Location
}
