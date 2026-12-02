function Invoke-NativeTest {
    $passed = $null
    $exact = $args -contains '--exact'
    & cargo test @args | ForEach-Object {
        Write-Output $_
        if ($_ -match '^test result: ok\. (\d+) passed; 0 failed;') {
            $passed = [int]$Matches[1]
        }
    }
    if ($LASTEXITCODE -ne 0) { throw "Native test failed: $args" }
    if ($null -eq $passed -or $passed -lt 1 -or ($exact -and $passed -ne 1)) {
        throw "Unexpected number of passing native tests ($passed): $args"
    }
}
