<#
.SYNOPSIS
  Empacota o Rabbit Droid para Windows (x64).

.DESCRIPTION
  Gera em dist\:
    RabbitDroid-<versão>-windows-x64.zip               os dois executáveis e o LEIA-ME, sem instalar nada
    RabbitDroid-<versão>-windows-x64-instalador.exe    instalador (menu Iniciar, PATH opcional, desinstalação)
    SHA256SUMS-windows.txt                             somas de verificação

  O instalador precisa do Inno Setup 6. Se não estiver instalado, o script tenta o Chocolatey
  (choco install innosetup). Use -SemInstalador para gerar só o .zip.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\empacotar-windows.ps1
  powershell -ExecutionPolicy Bypass -File scripts\empacotar-windows.ps1 -Versao 0.2.0 -PularBuild
#>
param(
  [string]$Versao = $env:VERSAO,
  [switch]$PularBuild,
  [switch]$SemInstalador
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$raiz = Split-Path -Parent $PSScriptRoot
Set-Location $raiz
function Passo([string]$texto) { Write-Host "`n==> $texto" -ForegroundColor Cyan }

if (-not $Versao) {
  $Versao = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
}
$Versao = $Versao.TrimStart('v')
# VERSIONINFO só aceita números: 0.2.0-beta.1 vira 0.2.0.
$versaoNum = ($Versao -split '[-+]')[0]

if (-not $PularBuild) {
  Passo 'Compilando a versão otimizada'
  cargo build --release --locked
  if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' }
}
$alvo = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $raiz 'target' }
$release = Join-Path $alvo 'release'
foreach ($exe in 'rabbit-droid.exe', 'RabbitDroid.exe') {
  if (-not (Test-Path (Join-Path $release $exe))) { throw "$exe não encontrado em $release. Rode sem -PularBuild." }
}

$dist = Join-Path $raiz 'dist'
$nome = "RabbitDroid-$Versao-windows-x64"
$trabalho = Join-Path $dist 'windows'
$pasta = Join-Path $trabalho $nome
$zip = Join-Path $dist "$nome.zip"
$instalador = Join-Path $dist "$nome-instalador.exe"
$somas = Join-Path $dist 'SHA256SUMS-windows.txt'
Remove-Item -Recurse -Force $trabalho, $zip, $instalador, $somas -ErrorAction SilentlyContinue

Passo "Montando $nome"
New-Item -ItemType Directory -Force $pasta | Out-Null
Copy-Item (Join-Path $release 'rabbit-droid.exe'), (Join-Path $release 'RabbitDroid.exe') $pasta
Copy-Item (Join-Path $raiz 'packaging\windows\LEIA-ME.txt') $pasta
Compress-Archive -Path $pasta -DestinationPath $zip -CompressionLevel Optimal -Force
$gerados = @($zip)

if (-not $SemInstalador) {
  Passo 'Gerando o instalador'
  $candidatos = @(
    (Get-Command iscc.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
  ) | Where-Object { $_ -and (Test-Path $_) }
  $iscc = $candidatos | Select-Object -First 1
  if (-not $iscc -and (Get-Command choco -ErrorAction SilentlyContinue)) {
    choco install innosetup -y --no-progress | Out-Host
    $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
  }
  if (-not $iscc -or -not (Test-Path $iscc)) {
    throw 'Inno Setup 6 não encontrado. Instale de https://jrsoftware.org/isdl.php ou rode com -SemInstalador.'
  }
  & $iscc /Qp "/DVersao=$Versao" "/DVersaoNum=$versaoNum" "/DOrigem=$pasta" "/DSaida=$dist" (Join-Path $raiz 'packaging\windows\rabbit-droid.iss')
  if ($LASTEXITCODE -ne 0) { throw 'o Inno Setup falhou' }
  $gerados += $instalador
}

Passo 'Somas de verificação'
$linhas = foreach ($f in $gerados) {
  '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower(), (Split-Path -Leaf $f)
}
[IO.File]::WriteAllLines($somas, [string[]]$linhas)
Get-Content $somas

if ($env:GITHUB_OUTPUT) {
  Add-Content -Path $env:GITHUB_OUTPUT -Value "versao=$Versao"
  Add-Content -Path $env:GITHUB_OUTPUT -Value "zip=$(Split-Path -Leaf $zip)"
  if (-not $SemInstalador) { Add-Content -Path $env:GITHUB_OUTPUT -Value "instalador=$(Split-Path -Leaf $instalador)" }
}
Passo "Pronto: $($gerados -join ', ')"
