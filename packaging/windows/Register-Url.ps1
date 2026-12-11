$ErrorActionPreference = 'Stop'
$executable = Join-Path $PSScriptRoot 'akaru-slint.exe'
if (!(Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw 'Keep this script beside akaru-slint.exe.'
}
$scheme = 'HKCU:\Software\Classes\akaru'
$null = New-Item -Path $scheme -Force
Set-Item -Path $scheme -Value 'URL:Akaru'
$null = New-ItemProperty -Path $scheme -Name 'URL Protocol' -PropertyType String -Value '' -Force
$null = New-Item -Path "$scheme\shell\open\command" -Force
Set-Item -Path "$scheme\shell\open\command" -Value ('"{0}" "%1"' -f $executable)
