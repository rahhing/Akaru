$ErrorActionPreference = 'Stop'
$executable = Join-Path $PSScriptRoot 'satra-slint.exe'
if (!(Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw 'Keep this script beside satra-slint.exe.'
}
$scheme = 'HKCU:\Software\Classes\satra'
$null = New-Item -Path $scheme -Force
Set-Item -Path $scheme -Value 'URL:Satra'
$null = New-ItemProperty -Path $scheme -Name 'URL Protocol' -PropertyType String -Value '' -Force
$null = New-Item -Path "$scheme\shell\open\command" -Force
Set-Item -Path "$scheme\shell\open\command" -Value ('"{0}" "%1"' -f $executable)
