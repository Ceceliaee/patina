$ErrorActionPreference = 'Stop'
$installer = Join-Path $env:RUNNER_TEMP 'nsis-3.13-setup.exe'
curl.exe --fail --silent --show-error --location --retry 3 --output $installer 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13-setup.exe'
if ($LASTEXITCODE -ne 0) { throw 'NSIS download failed' }
if ((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -ne 'DB9A1038BBC0E53FEF24F423FD609979BD578E942F1BE1198DB186D1C42652A3') { throw 'NSIS installer hash mismatch' }

$setup = Start-Process -FilePath $installer -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw "NSIS installation failed ($($setup.ExitCode))" }
$version = & "${env:ProgramFiles(x86)}/NSIS/makensis.exe" /VERSION
if ($LASTEXITCODE -ne 0 -or $version -cne 'v3.13') { throw "Unexpected NSIS version: $version" }
