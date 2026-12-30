param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'

# Check the binaries, since the build runner itself already has the redistributable.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$dumpbin = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\Host*\*\dumpbin.exe' |
    Select-Object -First 1
if (-not $dumpbin) { throw 'Cannot find dumpbin in the Visual Studio toolchain' }
foreach ($name in 'plinth.exe', 'plinth-pty.exe') {
    $dependencies = & $dumpbin /nologo /dependents (Join-Path $Directory $name)
    if ($LASTEXITCODE -ne 0) { throw "Cannot read dependencies of $name" }
    $runtime = $dependencies -match '^\s*(?:vcruntime|msvcp|concrt)\d[\w.]*\.dll\s*$'
    if ($runtime) { throw "$name requires the VC++ Redistributable: $($runtime -join ', ')" }
}
