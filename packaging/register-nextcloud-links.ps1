# Run from the extracted Windows package to enable Library's Open in RustReader action.
$ErrorActionPreference = 'Stop'
$reader = (Get-Item -LiteralPath (Join-Path $PSScriptRoot 'rustreader.exe')).FullName
$key = 'HKCU:\Software\Classes\rustreader'
New-Item -Path $key -Force | Out-Null
Set-Item -LiteralPath $key -Value 'URL:RustReader Nextcloud file'
New-ItemProperty -LiteralPath $key -Name 'URL Protocol' -Value '' -PropertyType String -Force | Out-Null
New-Item -Path "$key\shell\open\command" -Force | Out-Null
Set-Item -LiteralPath "$key\shell\open\command" -Value ('"{0}" "%1"' -f $reader)
Write-Output "Registered Nextcloud file links for $reader"
