$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

# Install only the native CLI. Neither npm configuration nor dependencies come from the checkout.
$version = '12.15.0'
$target = node -p 'process.platform + "-" + process.arch'
if ($target -notin 'linux-x64', 'win32-x64') { throw "Unsupported Web Sync runner $target" }
$prefix = Join-Path $env:RUNNER_TEMP 'web-sync-pnpm'
npm install --prefix $prefix --no-save --no-package-lock --ignore-scripts --no-audit --no-fund "@pnpm/exe.$target@$version"
if ($LASTEXITCODE -ne 0) { throw "pnpm bootstrap failed" }
$bin = Join-Path $prefix "node_modules/@pnpm/exe.$target"
$cli = if ($IsWindows) { 'pnpm.exe' } else { 'pnpm' }
if ((& (Join-Path $bin $cli) --version) -cne $version) { throw "pnpm version mismatch" }
[IO.File]::AppendAllText($env:GITHUB_PATH, "$bin`n")
