param([string]$Target = 'x86_64-pc-windows-msvc')
$ErrorActionPreference = 'Stop'
$platform = switch ($Target) {
    'x86_64-pc-windows-msvc'  { 'windows-x64' }
    'aarch64-pc-windows-msvc' { 'windows-arm64' }
    default { throw "unsupported Windows target: $Target" }
}
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$version = (& node "$PSScriptRoot/../common/version.mjs").Trim()
if ($LASTEXITCODE -ne 0) { throw 'cannot read the VERSION file' }
$bundle = "$root/target/$Target/release/bundle"
$work = Join-Path $env:RUNNER_TEMP 'plinth-installer-verification'
New-Item -ItemType Directory -Force $work | Out-Null
$update = "$root/crates/plinth-app/src/updates/installer/update.ps1"
# The NSIS installer changes the user's Path and the MSI changes the machine's.
function Get-CommandPath([string]$Kind) {
    $scope = if ($Kind -eq 'nsis') { 'User' } else { 'Machine' }
    @([Environment]::GetEnvironmentVariable('Path', $scope) -split ';' | ForEach-Object { $_.TrimEnd('\') })
}
# Only snapshot existing defaults. Never install a fake default handler on the runner.
function Get-ExtensionDefault([string]$Type) {
    $key = Get-Item -LiteralPath "$classes\.$Type" -ErrorAction SilentlyContinue
    if ($key) { $key.GetValue('') }
}
function Assert-ShellIntegration([bool]$FileMenu, [bool]$FolderMenu) {
    foreach ($type in @('md', 'markdown')) {
        $current = Get-ExtensionDefault $type
        if ($current -ne $defaults[$type]) { throw "${kind}: default for .$type changed" }
        $listed = Get-ItemProperty -LiteralPath "$classes\.$type\OpenWithProgids" -ErrorAction SilentlyContinue
        if ($null -eq $listed."plinth.$type") { throw "${kind}: Plinth absent from Open With for .$type" }
    }
    foreach ($path in @('SystemFileAssociations\.json', 'SystemFileAssociations\.md', 'SystemFileAssociations\.markdown', 'Directory', 'Directory\Background')) {
        $key = "$classes\$path\shell\plinth"
        $folder = $path.StartsWith('Directory')
        $enabled = if ($folder) { $FolderMenu } else { $FileMenu }
        if ((Test-Path -LiteralPath $key) -ne $enabled) { throw "${kind}: unexpected context menu state under $path" }
        if (-not $enabled) { continue }
        $verb = Get-ItemProperty -LiteralPath $key
        if (-not $verb.'(default)' -or $verb.Position -ne 'Bottom') { throw "${kind}: invalid label or position under $path" }
        if ($verb.Icon -ne "$directory\plinth.exe,0") { throw "${kind}: wrong icon under ${path}: $($verb.Icon)" }
        $argument = if ($folder) { '%V' } else { '%1' }
        $command = (Get-ItemProperty -LiteralPath "$key\command").'(default)'
        if ($command -ne "`"$directory\plinth.exe`" `"$argument`"") { throw "${kind}: wrong command under ${path}: $command" }
    }
}
# File associations and the file manager take the icon from the executable itself.
$shell = Add-Type -Name Shell -Namespace PlinthVerify -PassThru -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconEx(string file, int index, IntPtr large, IntPtr small, uint count);'
if ($shell::ExtractIconEx("$root/target/$Target/release/plinth.exe", -1, [IntPtr]::Zero, [IntPtr]::Zero, 0) -lt 1) { throw 'plinth.exe has no embedded icon' }
foreach ($kind in @('nsis', 'msi')) {
    $directory = Join-Path $work "$kind installation with spaces"
    $suffix = if ($kind -eq 'nsis') { '-setup.exe' } else { '.msi' }
    $payload = if ($kind -eq 'nsis') { 'plinth-setup.exe' } else { 'plinth-setup.msi' }
    # msiexec cannot open a package path written with forward slashes (error 1619).
    $setup = (Resolve-Path "$bundle/$kind/Plinth-$version-$platform$suffix").Path
    if ($kind -eq 'msi') {
        # This test reinstalls the same ProductCode. Windows Installer looks for
        # the original MSI filename during maintenance. Use the updater's name
        # for the initial install too, in a directory separate from staging.
        $initial = Join-Path $work $payload
        Copy-Item -LiteralPath $setup -Destination $initial -Force
        $setup = $initial
    }
    $classes = if ($kind -eq 'nsis') { 'HKCU:\Software\Classes' } else { 'HKLM:\Software\Classes' }
    $defaults = @{}
    foreach ($type in @('md', 'markdown')) {
        $defaults[$type] = Get-ExtensionDefault $type
    }
    # An earlier NSIS version listed plinth in each type's OpenWithProgids; installing must remove it.
    # `New-Item -Force` also creates missing parent keys, but it would recreate an existing key and
    # drop other programs' entries, so it runs only when the key is missing.
    # The Start menu and Windows' app lists show the name Plinth. The NSIS shortcut goes in the user's
    # Start menu, the MSI one in a Plinth folder of the machine's; an existing lowercase shortcut must
    # not keep its name.
    $menu = if ($kind -eq 'nsis') { [Environment]::GetFolderPath('Programs') } else { Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Plinth' }
    if ($kind -eq 'nsis') {
        # Upgrade from an old Setup with mandatory verbs. The old Markdown flag isn't consent.
        $prefs = 'HKCU:\Software\Plinth\plinth'
        if (-not (Test-Path -LiteralPath $prefs)) { New-Item -Force -Path $prefs | Out-Null }
        New-ItemProperty -Force -LiteralPath $prefs -Name Markdown -PropertyType DWord -Value 1 | Out-Null
        foreach ($path in @('SystemFileAssociations\.md', 'Directory', 'Directory\Background')) {
            $old = "$classes\$path\shell\plinth"
            if (-not (Test-Path -LiteralPath $old)) { New-Item -Path $old -Force | Out-Null }
        }
        Set-Content -LiteralPath (Join-Path $menu 'plinth.lnk') -Value ''
        $listing = "$classes\.json\OpenWithProgids"
        if (-not (Test-Path -LiteralPath $listing)) { New-Item -Force -Path $listing | Out-Null }
        New-ItemProperty -Force -LiteralPath $listing -Name 'plinth.JSON' -Value '' | Out-Null
    }
    try {
        if ($kind -eq 'nsis') {
            $process = Start-Process -FilePath $setup -ArgumentList "/S /D=$directory" -Wait -PassThru
        } else {
            $process = Start-Process msiexec.exe -ArgumentList "/i `"$setup`" /qn /norestart INSTALLFOLDER=`"$directory`"" -Wait -PassThru
        }
        if ($process.ExitCode -notin @(0, 1641, 3010)) { throw "$kind installation failed: $($process.ExitCode)" }
        foreach ($file in @('plinth.exe', 'plinth-pty.exe', 'conpty.dll', 'OpenConsole.exe', 'plinth-installation', 'bin/plinth', 'bin/plinth.cmd')) {
            if (-not (Test-Path "$directory/$file")) { throw "${kind}: missing $file" }
        }
        if ((Get-Content "$directory/bin/plinth" -Raw) -match "`r") { throw "${kind}: bin/plinth has CRLF line endings" }
        if ((Get-CommandPath $kind) -notcontains "$directory\bin") { throw "${kind}: bin is not on the Path" }
        if ((Get-Content "$directory/plinth-installation" -Raw).Trim() -ne $kind) { throw 'incorrect installation marker' }
        # Each type's ProgID shows the document icon of its group.
        foreach ($pair in @(@('JSON', 'json'), @('MARKDOWN', 'markdown'), @('MD', 'markdown'), @('RS', 'rust'), @('SQL', 'code'))) {
            $icon = (Get-ItemProperty -LiteralPath "$classes\plinth.$($pair[0])\DefaultIcon").'(default)'
            $icoPath = "$directory\icons\$($pair[1]).ico"
            if ($icon -ne "$icoPath,0") { throw "${kind}: wrong icon for $($pair[0]): $icon" }
            if (-not (Test-Path -LiteralPath $icoPath)) { throw "${kind}: missing $icoPath" }
        }
        $command = (Get-ItemProperty -LiteralPath "$classes\plinth.JSON\shell\open\command").'(default)'
        if ($command -ne "`"$directory\plinth.exe`" `"%1`"") { throw "${kind}: wrong open command: $command" }
        foreach ($ext in @('.json', '.md', '.markdown')) {
            if ($null -eq (Get-ItemProperty -LiteralPath "$classes\Applications\plinth.exe\SupportedTypes").$ext) { throw "${kind}: $ext is not a supported type" }
        }
        if ((Get-ItemProperty -LiteralPath "$classes\Applications\plinth.exe").FriendlyAppName -cne 'Plinth') { throw "${kind}: the application is not named Plinth" }
        $appPaths = if ($kind -eq 'nsis') { 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\plinth.exe' } else { 'HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths\plinth.exe' }
        if ((Get-ItemProperty -LiteralPath $appPaths).'(default)' -ne "$directory\plinth.exe") { throw "${kind}: wrong App Paths executable" }
        if ((Get-ItemProperty -LiteralPath $appPaths).Path.TrimEnd('\') -ne $directory) { throw "${kind}: wrong App Paths directory" }
        Assert-ShellIntegration $false $false
        # The plinth: URL scheme hands the whole link to plinth.exe.
        if ($null -eq (Get-ItemProperty -LiteralPath "$classes\plinth").'URL Protocol') { throw "${kind}: plinth is not a URL scheme" }
        $command = (Get-ItemProperty -LiteralPath "$classes\plinth\shell\open\command").'(default)'
        if ($command -ne "`"$directory\plinth.exe`" `"%1`"") { throw "${kind}: wrong URL scheme command: $command" }
        $link = Get-ChildItem -LiteralPath $menu -Filter 'plinth.lnk'
        if (@($link).Count -ne 1 -or $link.Name -cne 'Plinth.lnk') { throw "${kind}: the Start menu shortcut is not named Plinth" }
        if ($kind -eq 'msi' -and (Get-Item -LiteralPath $menu).Name -cne 'Plinth') { throw 'msi: the Start menu folder is not named Plinth' }
        if ($kind -eq 'nsis' -and (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\plinth').DisplayName -cne 'Plinth') { throw 'nsis: the installed app is not listed as Plinth' }
        # A handler listed under a type makes Windows ask which program to use, and for types it runs
        # on double-click (BAT, CMD) the question replaces running the script.
        foreach ($type in @('json', 'txt', 'bat', 'cmd')) {
            $listed = Get-ItemProperty -LiteralPath "$classes\.$type\OpenWithProgids" -ErrorAction SilentlyContinue
            if ($null -ne $listed -and $null -ne $listed."plinth.$type") { throw "${kind}: plinth is listed under .$type" }
        }
        foreach ($type in @('bat', 'cmd')) {
            if (Test-Path -LiteralPath "$classes\plinth.$type") { throw "${kind}: $type must not be registered" }
        }
        # Listing plinth under the types is the user's choice. Once chosen it survives a later silent
        # installation, which is how updates run; /FILETYPES=0 turns it off again.
        if ($kind -eq 'nsis') {
            $listed = { $null -ne (Get-ItemProperty -LiteralPath "$classes\.json\OpenWithProgids" -ErrorAction SilentlyContinue).'plinth.JSON' }
            foreach ($step in @(
                @('/FILEMENU=1 /FILETYPES=1', $true, $false, $true),
                @('', $true, $false, $true),
                @('/FILEMENU=0 /FOLDERMENU=1 /FILETYPES=0', $false, $true, $false),
                @('', $false, $true, $false),
                @('/FOLDERMENU=0', $false, $false, $false),
                @('/FILEMENU=1 /FOLDERMENU=1', $true, $true, $false)
            )) {
                $process = Start-Process -FilePath $setup -ArgumentList "/S $($step[0]) /D=$directory" -Wait -PassThru
                if ($process.ExitCode -ne 0) { throw "nsis installation with '$($step[0])' failed: $($process.ExitCode)" }
                if ((& $listed) -ne $step[3]) { throw "nsis: after '$($step[0])' the json listing is not $($step[3])" }
                Assert-ShellIntegration $step[1] $step[2]
            }
        } else {
            foreach ($step in @(
                @('ADDLOCAL=FileMenu', $true, $false),
                @('ADDLOCAL=FolderMenu REMOVE=FileMenu', $false, $true),
                @('REMOVE=FolderMenu', $false, $false),
                @('ADDLOCAL=FileMenu,FolderMenu', $true, $true)
            )) {
                $process = Start-Process msiexec.exe -ArgumentList "/i `"$setup`" /qn /norestart INSTALLFOLDER=`"$directory`" $($step[0])" -Wait -PassThru
                if ($process.ExitCode -notin @(0, 1641, 3010)) { throw "msi '$($step[0])' failed: $($process.ExitCode)" }
                Assert-ShellIntegration $step[1] $step[2]
            }
        }
        # Tampered or mismatched SHA-256 must be rejected before running the installer (anti-TOCTOU).
        $run = Join-Path $work '.plinth.update-test00000001'
        $staged = Join-Path $run $payload
        [void][IO.Directory]::CreateDirectory($run)
        [IO.File]::WriteAllText((Join-Path $run 'plinth.lock'), $payload)
        Copy-Item -LiteralPath $setup -Destination $staged -Force
        $resultPath = Join-Path $work "install-$kind.result"
        $env:PLINTH_UPDATE_RESULT = $resultPath
        $env:PLINTH_UPDATE_PARENT = '0'
        $env:PLINTH_UPDATE_SETUP = $staged
        $env:PLINTH_UPDATE_SHA256 = '0' * 64
        $env:PLINTH_UPDATE_EXE = "$directory/plinth.exe"
        $env:PLINTH_UPDATE_KIND = $kind
        $env:PLINTH_UPDATE_RELAUNCH = '0'
        & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $update -Raw)
        $tamperedStatus = $LASTEXITCODE
        Remove-Item Env:PLINTH_UPDATE_* -ErrorAction SilentlyContinue
        if ([IO.File]::ReadAllText($resultPath) -ne 'package') { throw "$kind failed to record package verification error" }
        if (Test-Path -LiteralPath $run) { throw "$kind updater left a failed package" }
        Remove-Item -LiteralPath $resultPath -Force
        if ($tamperedStatus -eq 0) { throw "$kind updater accepted mismatched SHA-256" }
        # A short-lived parent exercises the updater's wait before reinstalling.
        $parent = Start-Process powershell.exe -ArgumentList '-NoProfile -Command "Start-Sleep -Seconds 2"' -PassThru -WindowStyle Hidden
        # The updater is started the way the application starts it: `-Command` with the script
        # inlined, and its parameters in `PLINTH_UPDATE_*` environment variables. Passing them as
        # `-File` arguments would reach a script that no longer declares `param`, leaving every
        # parameter empty.
        $env:PLINTH_UPDATE_RESULT = $resultPath
        $env:PLINTH_UPDATE_PARENT = "$($parent.Id)"
        [void][IO.Directory]::CreateDirectory($run)
        [IO.File]::WriteAllText((Join-Path $run 'plinth.lock'), $payload)
        Copy-Item -LiteralPath $setup -Destination $staged -Force
        $env:PLINTH_UPDATE_SETUP = $staged
        $env:PLINTH_UPDATE_SHA256 = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
        $env:PLINTH_UPDATE_EXE = "$directory/plinth.exe"
        $env:PLINTH_UPDATE_KIND = $kind
        $env:PLINTH_UPDATE_RELAUNCH = '0'
        & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $update -Raw)
        $status = $LASTEXITCODE
        Remove-Item Env:PLINTH_UPDATE_* -ErrorAction SilentlyContinue
        if ($status -ne 0) {
            $detail = if (Test-Path -LiteralPath $resultPath) { [IO.File]::ReadAllText($resultPath) } else { "exit $status" }
            throw "$kind updater failed: $detail"
        }
        if (Test-Path -LiteralPath $run) { throw "$kind updater left the installed package" }
        if ([IO.File]::ReadAllText($resultPath).Trim() -notin @('installed', 'reboot')) { throw "$kind did not record completion" }
        Assert-ShellIntegration $true $true
        foreach ($file in @('plinth.exe', 'plinth-pty.exe')) {
            if ((Get-FileHash "$directory/$file").Hash -ne (Get-FileHash "$root/target/$Target/release/$file").Hash) {
                throw "$kind update changed $file"
            }
        }
    } finally {
        if ($kind -eq 'nsis' -and (Test-Path "$directory/uninstall.exe")) {
            $uninstall = Start-Process "$directory/uninstall.exe" -ArgumentList '/S' -Wait -PassThru
        } elseif ($kind -eq 'msi') {
            $uninstall = Start-Process msiexec.exe -ArgumentList "/x `"$setup`" /qn /norestart" -Wait -PassThru
        }
    }
    foreach ($file in @('plinth-pty.exe', 'conpty.dll', 'OpenConsole.exe')) {
        if (Test-Path "$directory/$file") { throw "${kind}: uninstall left $file behind" }
    }
    if ((Get-CommandPath $kind) -contains "$directory\bin") { throw "${kind}: uninstall left bin on the Path" }
    foreach ($type in @('JSON', 'MD', 'MARKDOWN')) {
        if (Test-Path -LiteralPath "$classes\plinth.$type") { throw "${kind}: uninstall left plinth.$type behind" }
    }
    foreach ($type in @('md', 'markdown')) {
        $upper = $type.ToUpperInvariant()
        if ((Get-ExtensionDefault $type) -ne $defaults[$type]) {
            throw "${kind}: uninstall changed the default for .$type"
        }
        $listed = Get-ItemProperty -LiteralPath "$classes\.$type\OpenWithProgids" -ErrorAction SilentlyContinue
        if ($null -ne $listed -and $null -ne $listed."plinth.$upper") {
            throw "${kind}: uninstall left plinth.$upper under .$type OpenWithProgids"
        }
    }
    if (Test-Path "$directory/icons") { throw "${kind}: uninstall left the icons behind" }
    if (Test-Path -LiteralPath "$classes\Applications\plinth.exe") { throw "${kind}: uninstall left the application behind" }
    if (Test-Path -LiteralPath $appPaths) { throw "${kind}: uninstall left App Paths behind" }
    foreach ($key in @('SystemFileAssociations\.json', 'SystemFileAssociations\.md', 'SystemFileAssociations\.markdown', 'Directory', 'Directory\Background')) {
        if (Test-Path -LiteralPath "$classes\$key\shell\plinth") { throw "${kind}: uninstall left the context menu under $key" }
    }
    if (Test-Path -LiteralPath "$classes\plinth") { throw "${kind}: uninstall left the URL scheme behind" }
    if (Test-Path -LiteralPath (Join-Path $menu 'Plinth.lnk')) { throw "${kind}: uninstall left the Start menu shortcut behind" }
    if ($kind -eq 'msi' -and $Target -eq 'x86_64-pc-windows-msvc') {
        & "$PSScriptRoot/verify-msi-migration.ps1" -Setup $setup -Work $work -Directory $directory
    }
}
# Both installers must be verified even when this track has no portable download.
if ($env:PLINTH_VERIFY_PORTABLE -ne 'false') {
    Expand-Archive "$bundle/portable/Plinth-$version-$platform-portable.zip" "$work/portable" -Force
    if (Test-Path "$work/portable/plinth-installation") { throw 'portable package contains an installation marker' }
    foreach ($file in @('plinth.exe', 'plinth-pty.exe', 'conpty.dll', 'OpenConsole.exe', 'bin/plinth', 'data/README.txt')) {
        if (-not (Test-Path "$work/portable/$file" -PathType Leaf)) { throw "portable package missing $file" }
    }
}
