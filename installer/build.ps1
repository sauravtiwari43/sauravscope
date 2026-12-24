# Builds the app, the installer and a portable zip into dist\.
# Needs Rust, Python 3 and Inno Setup 6.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    # Keep this computer's folder and user names out of the published exe.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$root=src") -join [char]0x1f
    cargo build --release --locked
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
    if ($LASTEXITCODE) { throw 'The app did not build.' }
    python installer\licenses.py
    if ($LASTEXITCODE) { throw 'Could not collect licences.' }

    $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) { throw 'Inno Setup 6 was not found.' }
    & $iscc /Qp "/DAppVersion=$version" installer\sauravscope.iss
    if ($LASTEXITCODE) { throw 'The installer did not build.' }

    $zip = "dist\SauravScope-$version-portable.zip"
    Compress-Archive -Force -DestinationPath $zip -Path target\release\sauravscope.exe, README.md, LICENSE, THIRD-PARTY-LICENSES.txt
    $sums = Get-Item "dist\SauravScope-Setup-$version.exe", $zip | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash $_ -Algorithm SHA256).Hash.ToLower(), $_.Name
    }
    [IO.File]::WriteAllText("$root\dist\SHA256SUMS.txt", ($sums -join "`n") + "`n")
    Get-ChildItem dist | Format-Table Name, Length
} finally {
    Pop-Location
}
