# Runs outside the application so Windows can replace both native executables.
# Passed with -Command; the parameters come from PLINTH_UPDATE_* environment variables.
$ErrorActionPreference = 'Stop'
$ParentId = [int]$env:PLINTH_UPDATE_PARENT
$Setup = $env:PLINTH_UPDATE_SETUP
$ExpectedSha256 = $env:PLINTH_UPDATE_SHA256
$Executable = $env:PLINTH_UPDATE_EXE
$Installer = $env:PLINTH_UPDATE_KIND
$Relaunch = $env:PLINTH_UPDATE_RELAUNCH
# Kept for the catch block: the environment variables are removed before the installer runs.
$Log = if ($Setup) { Join-Path (Split-Path -Parent $Setup) 'install-error.log' }
$setupLock = $null
try {
    # The installer and the relaunched application inherit this environment.
    Remove-Item -Path Env:PLINTH_UPDATE_*
    $parent = Get-Process -Id $ParentId -ErrorAction SilentlyContinue
    if ($parent) { $parent.WaitForExit() }
    # Hold a read-only shared handle while verifying SHA-256 and running the installer so
    # other processes cannot overwrite or rename $Setup during UAC elevation (anti-TOCTOU).
    if ([string]::IsNullOrWhiteSpace($ExpectedSha256)) { throw 'missing expected installer hash' }
    $setupLock = [System.IO.File]::Open(
        $Setup,
        [System.IO.FileMode]::Open,
        [System.IO.FileAccess]::Read,
        [System.IO.FileShare]::Read
    )
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $actualHash = ([System.BitConverter]::ToString($sha.ComputeHash($setupLock)) -replace '-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
    if ($actualHash -ne $ExpectedSha256.ToLowerInvariant()) {
        throw "installer hash mismatch: expected $ExpectedSha256, got $actualHash"
    }
    $directory = Split-Path -Parent $Executable
    if ($Installer -eq 'msi') {
        $parameters = @{
            FilePath = "$env:SystemRoot/System32/msiexec.exe"
            ArgumentList = "/i `"$Setup`" /qn /norestart INSTALLFOLDER=`"$directory`""
            Wait = $true
            PassThru = $true
        }
        $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
        if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { $parameters.Verb = 'RunAs' }
        $process = Start-Process @parameters
    } else {
        # NSIS requires /D to be last and unquoted; it consumes the remaining command line.
        $process = Start-Process -FilePath $Setup -ArgumentList "/S /D=$directory" -Wait -PassThru
    }
    if ($process.ExitCode -notin @(0, 1641, 3010)) { throw "installer failed with $($process.ExitCode)" }
    if ($Relaunch -eq '1') { Start-Process -FilePath $Executable -WorkingDirectory $directory }
    exit 0
} catch {
    # Writing the log must not replace the error being reported: `$Setup` is empty when the
    # caller passed no environment variables, and `Split-Path -Parent $null` would throw here.
    if ($Log) {
        try { $_ | Out-String | Set-Content -Path $Log -ErrorAction Stop }
        catch { Write-Error "could not write $Log" -ErrorAction Continue }
    }
    exit 1
} finally {
    if ($setupLock) { $setupLock.Dispose() }
}
