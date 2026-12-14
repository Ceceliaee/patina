# Resolve the running preview on every invocation, including after a hot reload.
# The installed application and other checkouts must never be fallback targets.
$ErrorActionPreference = 'Stop'
$temp = [regex]::Escape([IO.Path]::GetTempPath())
$processes = Get-Process -Name patina -ErrorAction SilentlyContinue
$sessions = @(
    foreach ($exe in ($processes.Path | Sort-Object -Unique)) {
        if ($exe -notmatch "^$($temp)patina-dev-[\w-]+\\bin-[\w-]+\\patina\.exe$") { continue }
        $bin = Split-Path -Parent $exe
        $session = Split-Path -Parent $bin
        $info = Join-Path $session 'cli.json'
        try {
            $config = Get-Content -LiteralPath $info -Raw -Encoding UTF8 | ConvertFrom-Json
        } catch {
            # An unrelated preview may have closed while we were enumerating.
            continue
        }
        if ($config.workspace -is [string] -and $config.workspace -eq $PSScriptRoot) {
            [pscustomobject]@{ Cli = Join-Path $bin 'patina.com'; Parent = $config.profile_parent }
        }
    }
)
if ($sessions.Count -ne 1) {
    throw "Expected one running Patina preview for this checkout, found $($sessions.Count)."
}
$cli = $sessions[0].Cli
$profileParent = $sessions[0].Parent
if ($profileParent -isnot [string] -or !$profileParent -or !(Test-Path -LiteralPath $cli -PathType Leaf)) {
    throw 'Patina preview is missing its CLI or profile. Check the development launcher.'
}
if ($args -match '^--profile-parent(=|$)') {
    throw 'The preview selects its own profile.'
}

# Forward native exit codes and UTF-8 plans even under Windows PowerShell.
$PSNativeCommandUseErrorActionPreference = $false
if ($MyInvocation.ExpectingInput) {
    $OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $input | & $cli --profile-parent $profileParent @args
} else {
    & $cli --profile-parent $profileParent @args
}
exit $LASTEXITCODE
