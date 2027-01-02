# Runs outside the application so Windows can replace both native executables.
# Passed with -Command; the parameters come from PLINTH_UPDATE_* environment variables.
$ErrorActionPreference = 'Stop'
$ParentId = [int]$env:PLINTH_UPDATE_PARENT
$Setup = $env:PLINTH_UPDATE_SETUP
$ExpectedSha256 = $env:PLINTH_UPDATE_SHA256
$Executable = $env:PLINTH_UPDATE_EXE
$Installer = $env:PLINTH_UPDATE_KIND
$Relaunch = $env:PLINTH_UPDATE_RELAUNCH
$Result = $env:PLINTH_UPDATE_RESULT
$Version = $env:PLINTH_UPDATE_VERSION
$setupLock = $null
$runLock = $null
$owned = $false
$stage = 'start'
function Save-Result([string]$value) {
    if ($Result) { [IO.File]::WriteAllText($Result, $value) }
}
function Wait-ForFiles([string]$directory) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    foreach ($file in @('plinth.exe', 'plinth-pty.exe', 'OpenConsole.exe', 'conpty.dll')) {
        $path = Join-Path $directory $file
        while ([IO.File]::Exists($path)) {
            try {
                $probe = [IO.File]::Open($path, 'Open', 'Read', 'None')
                $probe.Dispose()
                break
            } catch {
                $code = $_.Exception.GetBaseException().HResult -band 0xffff
                if ($code -notin @(32, 33) -or $timer.Elapsed.TotalSeconds -ge 10) { throw }
                Start-Sleep -Milliseconds 200
            }
        }
    }
}
try {
    # The installer and the relaunched application inherit this environment.
    Remove-Item -Path Env:PLINTH_UPDATE_*
    if ($ParentId -gt 0) {
        $parent = Get-Process -Id $ParentId -ErrorAction SilentlyContinue
        if ($parent) { $parent.WaitForExit() }
    }
    $run = [IO.Path]::GetDirectoryName($Setup)
    $payload = [IO.Path]::GetFileName($Setup)
    $marker = Join-Path $run 'plinth.lock'
    if ([IO.Path]::GetFileName($run) -cnotmatch '^\.plinth\.update-[a-zA-Z0-9]{12}$' -or
        [IO.Path]::GetDirectoryName($run) -ne [IO.Path]::GetDirectoryName($Result) -or
        $payload -cnotin @('plinth-setup.exe', 'plinth-setup.msi') -or
        ([IO.File]::GetAttributes($run) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected staging directory'
    }
    $runLock = [IO.File]::Open($marker, 'Open', 'Read', 'None')
    $reader = [IO.StreamReader]::new($runLock)
    if ($runLock.Length -gt 32 -or $reader.ReadToEnd() -cne $payload) { throw 'Unexpected payload' }
    $owned = $true
    $directory = Split-Path -Parent $Executable
    $stage = 'locked'
    Wait-ForFiles $directory
    $before = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
    # Retry sharing violations during both open and read. Keep the verified handle
    # through elevation and installation so the package cannot be replaced.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        try {
            $setupLock = [IO.File]::Open($Setup, [IO.FileMode]::Open, [IO.FileAccess]::Read, [System.IO.FileShare]::Read)
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $actualHash = [BitConverter]::ToString($sha.ComputeHash($setupLock)).Replace('-', '') }
            finally { $sha.Dispose() }
            break
        } catch {
            if ($setupLock) { $setupLock.Dispose(); $setupLock = $null }
            $code = $_.Exception.GetBaseException().HResult -band 0xffff
            if ($code -notin @(32, 33)) { $stage = 'package'; throw }
            if ($timer.Elapsed.TotalSeconds -ge 10) { throw }
            Start-Sleep -Milliseconds 200
        }
    }
    $stage = 'package'
    if (-not $ExpectedSha256 -or $actualHash -ne $ExpectedSha256) { throw 'Package verification failed' }
    $stage = 'installer'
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
    if ($process.ExitCode -notin @(0, 1641, 3010)) {
        $stage = "exit $($process.ExitCode)"
        throw 'Installer failed'
    }
    if ($process.ExitCode -in @(1641, 3010)) {
        # Other components can require a system restart even when plinth.exe changed.
        $stage = "reboot $Version"
        Save-Result $stage
        if ($process.ExitCode -eq 1641) { $Relaunch = '0' }
    } else {
        $stage = 'version'
        $after = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
        # CI also exercises a same-version maintenance install without a target version.
        if ($Version -and $before -eq $after) { throw 'Executable unchanged' }
        Save-Result "installed $Version"
    }
} catch {
    try { Save-Result $stage } catch { Write-Error 'Cannot record update result' -ErrorAction Continue }
    if ($Relaunch -eq '1' -and [IO.File]::Exists($Executable)) {
        try { Start-Process -FilePath $Executable -WorkingDirectory (Split-Path -Parent $Executable) }
        catch { Write-Error 'Cannot reopen Plinth' -ErrorAction Continue }
    }
    exit 1
} finally {
    if ($setupLock) { $setupLock.Dispose() }
    # Release the verified handle first. If deletion fails, leave the marker
    # for the startup sweep. Never remove the result or unrelated files.
    try {
        if ($owned) { [IO.File]::Delete($Setup) }
    } catch { $owned = $false }
    if ($runLock) { $runLock.Dispose() }
    if ($owned) {
        try {
            [IO.File]::Delete($marker)
            [IO.Directory]::Delete($run, $false)
        } catch { Write-Verbose 'Staging directory retained' }
    }
}
if ($Relaunch -eq '1') {
    try { Start-Process -FilePath $Executable -WorkingDirectory $directory }
    catch { if ($stage -notlike 'reboot *') { Save-Result 'relaunch' }; exit 1 }
}
exit 0
