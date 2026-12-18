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
# File associations and the file manager take the icon from the executable itself.
$shell = Add-Type -Name Shell -Namespace PlinthVerify -PassThru -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconEx(string file, int index, IntPtr large, IntPtr small, uint count);'
if ($shell::ExtractIconEx("$root/target/$Target/release/plinth.exe", -1, [IntPtr]::Zero, [IntPtr]::Zero, 0) -lt 1) { throw 'plinth.exe has no embedded icon' }
foreach ($kind in @('nsis', 'msi')) {
    $directory = Join-Path $work "$kind installation with spaces"
    $suffix = if ($kind -eq 'nsis') { '-setup.exe' } else { '.msi' }
    # msiexec cannot open a package path written with forward slashes (error 1619).
    $setup = (Resolve-Path "$bundle/$kind/Plinth-$version-$platform$suffix").Path
    $classes = if ($kind -eq 'nsis') { 'HKCU:\Software\Classes' } else { 'HKLM:\Software\Classes' }
    # An earlier NSIS version listed plinth in each type's OpenWithProgids; installing must remove it.
    # `New-Item -Force` also creates missing parent keys, but it would recreate an existing key and
    # drop other programs' entries, so it runs only when the key is missing.
    # The Start menu and Windows' app lists show the name Plinth. The NSIS shortcut goes in the user's
    # Start menu, the MSI one in a Plinth folder of the machine's; an existing lowercase shortcut must
    # not keep its name.
    $menu = if ($kind -eq 'nsis') { [Environment]::GetFolderPath('Programs') } else { Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Plinth' }
    if ($kind -eq 'nsis') {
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
        # Explorer context menu: supported types open the file, folders and their empty space open
        # the folder. The label follows the installer's language.
        foreach ($verb in @(@('SystemFileAssociations\.json', '%1'), @('SystemFileAssociations\.md', '%1'), @('SystemFileAssociations\.markdown', '%1'), @('Directory', '%V'), @('Directory\Background', '%V'))) {
            $key = "$classes\$($verb[0])\shell\plinth"
            if (-not (Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue).'(default)') { throw "${kind}: no context menu label under $($verb[0])" }
            $command = (Get-ItemProperty -LiteralPath "$key\command").'(default)'
            if ($command -ne "`"$directory\plinth.exe`" `"$($verb[1])`"") { throw "${kind}: wrong context menu command under $($verb[0]): $command" }
        }
        # Markdown files (.md and .markdown) are associated by default.
        foreach ($type in @('md', 'markdown')) {
            $upper = $type.ToUpperInvariant()
            if ((Get-ItemProperty -LiteralPath "$classes\.$type").'(default)' -ne "plinth.$upper") { throw "${kind}: .$type default handler is not plinth.$upper" }
            $listed = Get-ItemProperty -LiteralPath "$classes\.$type\OpenWithProgids" -ErrorAction SilentlyContinue
            if ($null -eq $listed -or $null -eq $listed."plinth.$upper") { throw "${kind}: plinth.$upper is not listed under .$type OpenWithProgids" }
        }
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
            $mdAssociated = { (Get-ItemProperty -LiteralPath "$classes\.md" -ErrorAction SilentlyContinue).'(default)' -eq 'plinth.MD' }
            foreach ($step in @(@('/FILETYPES=1', $true), @('', $true), @('/FILETYPES=0', $false), @('', $false))) {
                $process = Start-Process -FilePath $setup -ArgumentList "/S $($step[0]) /D=$directory" -Wait -PassThru
                if ($process.ExitCode -ne 0) { throw "nsis installation with '$($step[0])' failed: $($process.ExitCode)" }
                if ((& $listed) -ne $step[1]) { throw "nsis: after '$($step[0])' the json listing is not $($step[1])" }
                if (-not (& $mdAssociated)) { throw "nsis: after '$($step[0])' .md lost its default association" }
            }
            foreach ($step in @(@('/MARKDOWN=0', $false), @('', $false), @('/MARKDOWN=1', $true), @('', $true))) {
                $process = Start-Process -FilePath $setup -ArgumentList "/S $($step[0]) /D=$directory" -Wait -PassThru
                if ($process.ExitCode -ne 0) { throw "nsis installation with '$($step[0])' failed: $($process.ExitCode)" }
                if ((& $mdAssociated) -ne $step[1]) { throw "nsis: after '$($step[0])' the md association is not $($step[1])" }
            }
            # Unassociating must not overwrite another application's .md handler.
            Set-ItemProperty -LiteralPath "$classes\.md" -Name '(default)' -Value 'Other.Markdown'
            $process = Start-Process -FilePath $setup -ArgumentList "/S /MARKDOWN=0 /D=$directory" -Wait -PassThru
            if ($process.ExitCode -ne 0) { throw "nsis installation preserving Other.Markdown failed: $($process.ExitCode)" }
            if ((Get-ItemProperty -LiteralPath "$classes\.md").'(default)' -ne 'Other.Markdown') { throw 'nsis: unassociating overwrote non-Plinth .md handler' }
            $process = Start-Process -FilePath $setup -ArgumentList "/S /MARKDOWN=1 /D=$directory" -Wait -PassThru
            if ($process.ExitCode -ne 0) { throw "nsis installation restoring Markdown failed: $($process.ExitCode)" }
        }
        # Tampered or mismatched SHA-256 must be rejected before running the installer (anti-TOCTOU).
        $tampered = Join-Path $work "tampered-$kind$suffix"
        Copy-Item -LiteralPath $setup -Destination $tampered -Force
        $env:PLINTH_UPDATE_PARENT = '0'
        $env:PLINTH_UPDATE_SETUP = $tampered
        $env:PLINTH_UPDATE_SHA256 = '0' * 64
        $env:PLINTH_UPDATE_EXE = "$directory/plinth.exe"
        $env:PLINTH_UPDATE_KIND = $kind
        $env:PLINTH_UPDATE_RELAUNCH = '0'
        & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $update -Raw)
        $tamperedStatus = $LASTEXITCODE
        Remove-Item Env:PLINTH_UPDATE_* -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $tampered, (Join-Path $work 'install-error.log') -Force -ErrorAction SilentlyContinue
        if ($tamperedStatus -eq 0) { throw "$kind updater accepted mismatched SHA-256" }
        # A short-lived parent exercises the updater's wait before reinstalling.
        $parent = Start-Process powershell.exe -ArgumentList '-NoProfile -Command "Start-Sleep -Seconds 2"' -PassThru -WindowStyle Hidden
        # The updater is started the way the application starts it: `-Command` with the script
        # inlined, and its parameters in `PLINTH_UPDATE_*` environment variables. Passing them as
        # `-File` arguments would reach a script that no longer declares `param`, leaving every
        # parameter empty.
        $env:PLINTH_UPDATE_PARENT = "$($parent.Id)"
        $env:PLINTH_UPDATE_SETUP = $setup
        $env:PLINTH_UPDATE_SHA256 = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
        $env:PLINTH_UPDATE_EXE = "$directory/plinth.exe"
        $env:PLINTH_UPDATE_KIND = $kind
        $env:PLINTH_UPDATE_RELAUNCH = '0'
        & powershell.exe -NoProfile -NonInteractive -Command (Get-Content -LiteralPath $update -Raw)
        $status = $LASTEXITCODE
        Remove-Item Env:PLINTH_UPDATE_* -ErrorAction SilentlyContinue
        if ($status -ne 0) {
            $errLog = Join-Path (Split-Path -Parent $setup) 'install-error.log'
            $detail = if (Test-Path -LiteralPath $errLog) { (Get-Content -LiteralPath $errLog -Raw).Trim() } else { "exit $status" }
            throw "$kind updater failed: $detail"
        }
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
        if ((Get-ItemProperty -LiteralPath "$classes\.$type" -ErrorAction SilentlyContinue).'(default)' -eq "plinth.$upper") {
            throw "${kind}: uninstall left .$type default handler"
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
Expand-Archive "$bundle/portable/Plinth-$version-$platform-portable.zip" "$work/portable" -Force
if ((Test-Path "$work/portable/plinth-installation") -or -not (Test-Path "$work/portable/plinth.exe") -or -not (Test-Path "$work/portable/plinth-pty.exe") -or -not (Test-Path "$work/portable/conpty.dll") -or -not (Test-Path "$work/portable/OpenConsole.exe") -or -not (Test-Path "$work/portable/bin/plinth") -or -not (Test-Path "$work/portable/data/README.txt")) { throw 'invalid portable layout' }
