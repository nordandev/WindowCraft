# Made by Nordan
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [ValidateSet('x64','arm64')] [string] $Architecture,
    [Parameter(Mandatory)] [string] $Previous
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:NORDAN_RUNNER -ne 'github-hosted') {
    throw 'Run installer tests on a disposable GitHub-hosted runner.'
}
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne $Architecture) {
    throw "Expected a native $Architecture runner."
}

function Invoke-Package([string] $Path, [string] $Operation, [int] $ExpectedExitCode = 0) {
    if ($Path.EndsWith('.msi')) {
        $mode = if ($Operation -eq 'install') { '/i' } else { '/x' }
        $arguments = "$mode ""$Path"" /qn /norestart"
        $Path = "$env:SystemRoot\System32\msiexec.exe"
    } else {
        $arguments = "/$Operation /quiet /norestart LaunchWindowCraft=0"
    }
    $process = Start-Process $Path -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne $ExpectedExitCode) {
        throw "$Operation for $Path returned $($process.ExitCode), expected $ExpectedExitCode."
    }
}

function Assert-Installed([string] $Expected, [string] $Portable) {
    if ((Get-Item $exe).VersionInfo.ProductVersion -ne $Expected) { throw "Expected $Expected." }
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash $Portable).Hash) { throw 'Installed binary mismatch.' }
    if (!(Test-Path -LiteralPath $shortcut)) { throw 'Start menu shortcut missing.' }
    if ($Expected -eq $Version -and (Get-Item $cli).VersionInfo.ProductVersion -ne $Expected) {
        throw "Expected CLI version $Expected."
    }
    & $cli --version
    if ($LASTEXITCODE) { throw 'Installed CLI failed.' }
}

$exe = "$env:ProgramFiles\WindowCraft\windowcraft.exe"
$cli = "$env:ProgramFiles\WindowCraft\windowcraft-cli.exe"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\WindowCraft.lnk"
$data = Join-Path $env:LOCALAPPDATA 'WindowCraft'
$marker = Join-Path $data 'upgrade-check.txt'
$old = "$PWD\previous\WindowCraft-$Previous-$Architecture"
$new = "$PWD\dist\WindowCraft-$Version-$Architecture"
foreach ($path in $exe,$cli,$shortcut,$data) {
    if (Test-Path -LiteralPath $path) { throw "Expected a clean runner, found $path." }
}
$portable = Start-Process "$new-portable.exe" -ArgumentList '--version' -WindowStyle Hidden -PassThru -Wait
if ($portable.ExitCode) { throw 'Portable failed.' }
Write-Host "PASS Portable $Architecture"
foreach ($suffix in '.msi','-setup.exe') {
    Invoke-Package "$old$suffix" install
    Assert-Installed $Previous "$old-portable.exe"
    [void][IO.Directory]::CreateDirectory($data)
    [IO.File]::WriteAllText($marker, $Previous)
    Invoke-Package "$new$suffix" install
    Assert-Installed $Version "$new-portable.exe"
    if ([IO.File]::ReadAllText($marker) -ne $Previous) { throw 'Upgrade lost user data.' }
    if ($suffix -eq '.msi') {
        $held = [IO.File]::Open($marker, 'Open', 'Read', 'None')
        try {
            Invoke-Package "$new$suffix" uninstall 1603
        } finally {
            $held.Dispose()
        }
        Assert-Installed $Version "$new-portable.exe"
        if (!(Test-Path -LiteralPath $marker)) { throw 'Uninstall lost the locked file.' }
        Write-Host "PASS Locked data blocked MSI removal on $Architecture"
    }
    Invoke-Package "$new$suffix" uninstall
    foreach ($path in $exe,$cli,$shortcut,$data) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall left $path." }
    }
    Write-Host "PASS $suffix $Architecture $Previous -> $Version and uninstall"
}
