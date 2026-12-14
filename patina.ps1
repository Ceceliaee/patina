# Resolve the running preview on every invocation, including after a hot reload.
# The installed application and other checkouts must never be fallback targets.
$ErrorActionPreference = 'Stop'
# Windows may use an 8.3 alias for TEMP or the checkout while PowerShell
# expands it in the script path. Compare the same spelling on both sides.
$temp = [regex]::Escape([IO.Path]::GetFullPath([IO.Path]::GetTempPath()))
$workspace = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$executables = foreach ($process in (Get-Process -Name patina -ErrorAction SilentlyContinue)) {
    try {
        $path = $process.Path
        if ($path) { [IO.Path]::GetFullPath($path) }
    } catch {
        # A process may have exited before we could read its executable path.
        continue
    }
}
$sessions = @(
    foreach ($exe in ($executables | Sort-Object -Unique)) {
        if ($exe -notmatch "^$($temp)patina-dev-[\w-]+\\bin-[\w-]+\\patina\.exe$") { continue }
        $bin = Split-Path -Parent $exe
        $session = Split-Path -Parent $bin
        $info = Join-Path $session 'cli.json'
        try {
            $config = Get-Content -LiteralPath $info -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($config.workspace -isnot [string] -or ![IO.Path]::IsPathRooted($config.workspace)) { continue }
            $checkout = [IO.Path]::GetFullPath($config.workspace).TrimEnd('\')
        } catch {
            # An unrelated preview may have closed while we were enumerating.
            continue
        }
        if ([string]::Equals($checkout, $workspace, [StringComparison]::OrdinalIgnoreCase)) {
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
