# Made by Nordan
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [ValidateSet('x64','arm64')] [string] $Architecture,
    [Parameter(Mandatory)] [string] $Previous
)
$ErrorActionPreference = 'Stop'
$vm = $env:COMPUTERNAME -eq 'WCTEST' -and (Get-CimInstance Win32_ComputerSystem).Model -eq 'Virtual Machine'
if (!$vm -and !($env:GITHUB_ACTIONS -eq 'true' -and $env:NORDAN_RUNNER -eq 'github-hosted')) {
    throw 'Run installer tests in WCTest or on a GitHub-hosted runner.'
}
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne $Architecture) {
    throw "Expected a native $Architecture runner."
}

function Invoke-Package([string] $Path, [string] $Operation) {
    if ($Path.EndsWith('.msi')) {
        $mode = if ($Operation -eq 'install') { '/i' } else { '/x' }
        $arguments = "$mode ""$Path"" /qn /norestart"
        $Path = "$env:SystemRoot\System32\msiexec.exe"
    } else {
        $arguments = "/$Operation /quiet /norestart LaunchWindowCraft=0"
    }
    $process = Start-Process $Path -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode) { throw "$Operation failed for $Path ($($process.ExitCode))." }
}

function Assert-Installed([string] $Expected, [string] $Portable) {
    if ((Get-Item $exe).VersionInfo.ProductVersion -ne $Expected) { throw "Expected $Expected." }
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash $Portable).Hash) { throw 'Installed binary mismatch.' }
    if (!(Test-Path -LiteralPath $shortcut)) { throw 'Start menu shortcut missing.' }
    if (!(Test-Path -LiteralPath $cli)) { throw 'Installed CLI missing.' }
    & $cli --version
    if ($LASTEXITCODE) { throw 'Installed CLI failed.' }
}

$exe = "$env:ProgramFiles\WindowCraft\windowcraft.exe"
$cli = "$env:ProgramFiles\WindowCraft\windowcraft-cli.exe"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\WindowCraft.lnk"
$old = "$PWD\previous\WindowCraft-$Previous-$Architecture"
$new = "$PWD\dist\WindowCraft-$Version-$Architecture"
foreach ($path in $exe,$cli,$shortcut) {
    if (Test-Path -LiteralPath $path) { throw "Expected a clean runner, found $path." }
}
$portable = Start-Process "$new-portable.exe" -ArgumentList '--version' -WindowStyle Hidden -PassThru -Wait
if ($portable.ExitCode) { throw 'Portable failed.' }
Write-Host "PASS Portable $Architecture"
foreach ($suffix in '.msi','-setup.exe') {
    Invoke-Package "$old$suffix" install
    Assert-Installed $Previous "$old-portable.exe"
    Invoke-Package "$new$suffix" install
    Assert-Installed $Version "$new-portable.exe"
    Invoke-Package "$new$suffix" uninstall
    foreach ($path in $exe,$cli,$shortcut) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall left $path." }
    }
    Write-Host "PASS $suffix $Architecture $Previous -> $Version and uninstall"
}
