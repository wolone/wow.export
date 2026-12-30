# Assemble an unsigned local Windows x64 portable release; does not publish or install.
[CmdletBinding()]
param(
    [switch]$Offline,
    [string]$OutputDirectory = "target/dist"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    if ((git branch --show-current) -ne "rust" -and -not $env:CI) {
        throw "Package Rust from the rust branch"
    }
    $cargoArgs = @("--locked")
    if ($Offline) { $cargoArgs += "--offline" }
    cargo build -p wow-export-app --release @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "Release build failed" }
    $metadata = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc @cargoArgs | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "Dependency metadata failed" }
    $app = $metadata.packages | Where-Object name -eq "wow-export-app" | Select-Object -First 1
    $commit = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw "Git revision lookup failed" }
    $name = "wow-export-rust-$($app.version)-win-x64-$($commit.Substring(0,8))"
    $out = New-Item -ItemType Directory -Force -Path $OutputDirectory
    $stage = Join-Path $out.FullName $name
    $zip = "$stage.zip"
    if ((Test-Path -LiteralPath $stage) -or (Test-Path -LiteralPath $zip)) {
        throw "Package already exists; choose a new OutputDirectory"
    }
    New-Item -ItemType Directory -Path $stage | Out-Null
    $exe = Join-Path $metadata.target_directory "release/wow-export-app.exe"
    Copy-Item -LiteralPath $exe -Destination $stage
    Copy-Item -LiteralPath "LICENSE" -Destination $stage
    Copy-Item -LiteralPath "docs/release.md" -Destination (Join-Path $stage "README.md")
    # Ship the original Blender add-on as a conventional installable ZIP.
    $addon = New-Item -ItemType Directory -Path (Join-Path $stage "io_scene_wowobj")
    foreach ($file in @("__init__.py","animation_processor.py","import_wowobj.py","rust_compat.py","logo.png","README.txt")) {
        Copy-Item -LiteralPath (Join-Path "addons/blender/io_scene_wowobj" $file) -Destination $addon.FullName
    }
    Compress-Archive -LiteralPath $addon.FullName -DestinationPath (Join-Path $stage "wow-export-blender-addon.zip")
    $notices = New-Item -ItemType Directory -Path (Join-Path $stage "licenses")
    $lines = @("# Third-party dependency inventory", "", "Cargo metadata for the Windows x64 target, including build/test dependencies.", "")
    foreach ($dep in ($metadata.packages | Where-Object source | Sort-Object name,version)) {
        $depName = "$($dep.name)-$($dep.version)"
        $depRoot = Split-Path -Parent $dep.manifest_path
        $files = @(Get-ChildItem -LiteralPath $depRoot -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)([-._].*|$)')
        if ($dep.license_file) {
            $explicit = Get-Item -LiteralPath (Join-Path $depRoot $dep.license_file)
            if ($explicit.FullName -notin $files.FullName) { $files += $explicit }
        }
        $license = if ($dep.license) { $dep.license } else { "See license file" }
        $lines += "- $depName : $license"
        if ($files.Count -gt 0) {
            $destination = New-Item -ItemType Directory -Path (Join-Path $notices.FullName $depName)
            foreach ($file in $files) { Copy-Item -LiteralPath $file.FullName -Destination $destination.FullName }
        } else {
            $lines += "  - No root license text found in cached package; review before external distribution."
        }
    }
    $lines | Set-Content -LiteralPath (Join-Path $stage "THIRD-PARTY.md") -Encoding utf8
    @("Version: $($app.version)","Commit: $commit","Rust: $(rustc --version)","Target: x86_64-pc-windows-msvc","Unsigned portable development build","Executable SHA256: $((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash)") |
        Set-Content -LiteralPath (Join-Path $stage "BUILD.txt") -Encoding utf8
    Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($zip))" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    Write-Output "Package: $zip"
    Write-Output "SHA256: $hash"
} finally {
    Pop-Location
}
