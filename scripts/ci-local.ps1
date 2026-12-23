<#
.SYNOPSIS
    Compuerta de CI local para gitTracer (Etapa 0 / SPEC-001+).
.DESCRIPTION
    Verifica determinismo del fixture simple-linear, formato (rustfmt),
    linter estatico (clippy con -D warnings), suite de pruebas (--workspace)
    y compilacion completa de produccion (--release).
#>
[CmdletBinding()]
param(
    [switch]$Offline
)

$ErrorActionPreference = "Stop"

function Ensure-WindowsMsvcEnv {
    if ($env:OS -ne "Windows_NT") {
        return
    }
    if (Get-Command link.exe -ErrorAction SilentlyContinue) {
        return
    }

    $vsRoots = @(
        "C:\Program Files\Microsoft Visual Studio\2022",
        "C:\Program Files\Microsoft Visual Studio\18"
    )
    $msvcToolRoot = $null
    foreach ($root in $vsRoots) {
        if (Test-Path $root) {
            $candidate = Get-ChildItem -Path $root -Filter "link.exe" -Recurse -ErrorAction SilentlyContinue |
                Where-Object { $_.FullName -like "*\bin\Hostx64\x64\link.exe" } |
                Select-Object -First 1
            if ($candidate) {
                $msvcToolRoot = (Get-Item $candidate.DirectoryName).Parent.Parent.Parent.FullName
                break
            }
        }
    }

    $sdkRoot = "C:\Program Files (x86)\Windows Kits\10"
    $sdkVer = $null
    if (Test-Path "$sdkRoot\Lib") {
        $sdkVer = Get-ChildItem -Path "$sdkRoot\Lib" -Directory |
            Sort-Object Name -Descending |
            Select-Object -First 1 -ExpandProperty Name
    }

    if ($msvcToolRoot -and $sdkVer) {
        $env:PATH = "$msvcToolRoot\bin\Hostx64\x64;$sdkRoot\bin\$sdkVer\x64;$env:PATH"
        $env:LIB = "$msvcToolRoot\lib\x64;$sdkRoot\Lib\$sdkVer\um\x64;$sdkRoot\Lib\$sdkVer\ucrt\x64"
        $env:INCLUDE = "$msvcToolRoot\include;$sdkRoot\Include\$sdkVer\ucrt;$sdkRoot\Include\$sdkVer\um;$sdkRoot\Include\$sdkVer\shared"
    }
}

function Invoke-GateStep {
    param(
        [string]$Label,
        [scriptblock]$Action
    )
    Write-Host "==> $Label" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) {
        throw "Fallo en paso '$Label' (codigo de salida $LASTEXITCODE)."
    }
}

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    Ensure-WindowsMsvcEnv
    $cargoFlags = @()
    if ($Offline) {
        $cargoFlags += "--offline"
    }

    Invoke-GateStep "1/5 Verificar fixtures deterministas (simple-linear, merge-commit y with-renames)" {
        python fixtures/repos/generate_simple_linear.py --verify
        if ($LASTEXITCODE -ne 0) {
            throw "Fallo la verificacion determinista de simple-linear."
        }
        python fixtures/repos/generate_merge_commit.py --verify
        if ($LASTEXITCODE -ne 0) {
            throw "Fallo la verificacion determinista de merge-commit."
        }
        python fixtures/repos/generate_with_renames.py --verify
    }
    Invoke-GateStep "2/5 Verificar formato (cargo fmt)" {
        cargo fmt --all -- --check
    }
    Invoke-GateStep "3/5 Ejecutar linter estatico (cargo clippy)" {
        cargo clippy --workspace --all-targets @cargoFlags -- -D warnings
    }
    Invoke-GateStep "4/5 Ejecutar suite de pruebas (--workspace)" {
        cargo test --workspace @cargoFlags
    }
    Invoke-GateStep "5/5 Compilar build de produccion (--release)" {
        cargo build --release --workspace @cargoFlags
    }

    Write-Host "Compuerta de CI local completada sin errores." -ForegroundColor Green
}
finally {
    Pop-Location
}
