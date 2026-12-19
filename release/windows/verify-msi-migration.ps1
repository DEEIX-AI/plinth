param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
# Use only on a clean runner. The two Plinth fixtures deliberately reuse shipped ProductCodes.
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
function Install-LegacyFixture([string]$Label, [string]$Code, [string]$Version) {
    if (Test-Path -LiteralPath "$uninstallKey\{$Code}") { throw "Already installed: $Code" }
    $wix = "${env:ProgramFiles(x86)}\WiX Toolset v3.14\bin"
    $base = Join-Path $work $Label
    & "$wix/candle.exe" -nologo -arch x64 "-dLabel=$Label" "-dCode=$Code" "-dVersion=$Version" -out "$base.wixobj" "$PSScriptRoot/legacy-fixture.wxs" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "candle failed for $Label" }
    & "$wix/light.exe" -nologo -out "$base.msi" "$base.wixobj" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "light failed for $Label" }
    $result = Start-Process msiexec.exe -ArgumentList "/i `"$base.msi`" /qn /norestart" -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "$Label fixture install failed: $($result.ExitCode)" }
    return "{$Code}"
}
function Assert-LegacyProducts([bool]$Migrated) {
    $markers = Get-ItemProperty 'HKLM:\Software\Plinth\InstallerTests'
    foreach ($label in $fixtures.Keys) {
        $expected = !$Migrated -or $label -eq 'Winc'
        $registered = Test-Path -LiteralPath "$uninstallKey\$($fixtures[$label])"
        if ($registered -ne $expected -or ($markers.$label -eq 1) -ne $expected) {
            throw "msi: wrong registration or marker for $label (expected installed=$expected)"
        }
    }
}

$fixtures = @{}
try {
    $fixtures.Stable = Install-LegacyFixture Stable '99475197-652D-4857-B595-CE6B5385F4C0' '0.0.8'
    $fixtures.Beta = Install-LegacyFixture Beta 'CFB75744-3557-490C-9A1A-D16D82C9EB47' '0.1.0.4'
    # Same UpgradeCode and version as Stable, different ProductCode.
    $fixtures.Winc = Install-LegacyFixture Winc ([guid]::NewGuid().ToString('D').ToUpperInvariant()) '0.0.8'
    Assert-LegacyProducts $false
    $process = Start-Process msiexec.exe -ArgumentList "/i `"$Setup`" /qn /norestart INSTALLFOLDER=`"$Directory`"" -Wait -PassThru
    if ($process.ExitCode -notin @(0, 1641, 3010)) { throw "msi migration failed: $($process.ExitCode)" }
    try {
        Assert-LegacyProducts $true
        if (-not (Test-Path "$Directory/plinth.exe")) { throw 'msi migration lost plinth.exe' }
        foreach ($path in @('Directory', 'Directory\Background', 'SystemFileAssociations\.md')) {
            if (Test-Path -LiteralPath "HKLM:\Software\Classes\$path\shell\plinth") {
                throw "msi: legacy menu survived migration under $path"
            }
        }
        $settings = Get-ItemProperty 'HKLM:\Software\Plinth\plinth\MSI'
        if ($settings.'File Types' -ne 1 -or $null -ne $settings.'Markdown Association') {
            throw 'msi migration changed the file association choices'
        }
    } finally {
        $result = Start-Process msiexec.exe -ArgumentList "/x `"$Setup`" /qn /norestart" -Wait -PassThru
        if ($result.ExitCode -notin @(0, 1641, 3010)) { throw "msi uninstall failed: $($result.ExitCode)" }
    }
    Assert-LegacyProducts $true
} finally {
    foreach ($code in $fixtures.Values) {
        if (Test-Path -LiteralPath "$uninstallKey\$code") {
            $result = Start-Process msiexec.exe -ArgumentList "/x $code /qn /norestart" -Wait -PassThru
            if ($result.ExitCode -ne 0) { throw "fixture cleanup failed for $code" }
        }
    }
}
