#!/usr/bin/env pwsh
# AIRunning v1.0 Windows MSI 打包脚本
# 依赖：WiX Toolset 3.x（https://wixtoolset.org/）
# 用法：.\scripts\package_msi.ps1 -Version 1.0.0

[CmdletBinding()]
param(
    [string]$Version = "1.0.0",
    [string]$OutputDir = "dist",
    [string]$Arch = "x64"
)

$ErrorActionPreference = "Stop"

# 路径
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$Root = Resolve-Path (Join-Path $ScriptDir "..")
$BinDir = Join-Path $Root "target\release"
$WebDir = Join-Path $Root "web\dist"

if (-not (Test-Path $BinDir)) {
    throw "请先 cargo build --release"
}
if (-not (Test-Path $WebDir)) {
    throw "请先 (cd web && npm run build)"
}

$Stage = Join-Path $Root "stage"
$StageBin = Join-Path $Stage "bin"
$StageWeb = Join-Path $Stage "web"
$StageEtc = Join-Path $Stage "etc"

if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Path $StageBin, $StageWeb, $StageEtc | Out-Null

# 拷贝二进制
Copy-Item (Join-Path $BinDir "airunning.exe") $StageBin
Copy-Item (Join-Path $BinDir "air.exe") $StageBin
Copy-Item (Join-Path $Root "config.yaml") $StageEtc

# 拷贝 Web UI
Copy-Item -Recurse (Join-Path $WebDir "*") $StageWeb

# WiX 源文件
$WixSrc = @"
<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="AIRunning" Version="$Version" Manufacturer="AIRunning Team" UpgradeCode="11111111-2222-3333-4444-555555555555">
    <Package InstallerVersion="500" Compressed="yes" InstallScope="perMachine" Platform="$Arch" Description="AIRunning v$Version" />
    <MediaTemplate EmbedCab="yes" />
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder">
        <Directory Id="INSTALLDIR" Name="AIRunning">
          <Directory Id="BinDir" Name="bin" />
          <Directory Id="WebDir" Name="web" />
          <Directory Id="EtcDir" Name="etc" />
        </Directory>
      </Directory>
      <Directory Id="ProgramMenuFolder">
        <Directory Id="ApplicationProgramsFolder" Name="AIRunning" />
      </Directory>
    </Directory>
    <DirectoryRef Id="BinDir">
      <Component Id="AirunningExe" Guid="*">
        <File Source="$StageBin\airunning.exe" KeyPath="yes" />
      </Component>
      <Component Id="AirExe" Guid="*">
        <File Source="$StageBin\air.exe" KeyPath="yes" />
      </Component>
    </DirectoryRef>
    <DirectoryRef Id="WebDir">
      <Component Id="WebFiles" Guid="*">
        <File Source="$StageWeb\index.html" KeyPath="yes" />
      </Component>
    </DirectoryRef>
    <DirectoryRef Id="EtcDir">
      <Component Id="ConfigFile" Guid="*">
        <File Source="$StageEtc\config.yaml" KeyPath="yes" />
      </Component>
    </DirectoryRef>
    <Feature Id="Complete" Title="AIRunning" Level="1">
      <ComponentRef Id="AirunningExe" />
      <ComponentRef Id="AirExe" />
      <ComponentRef Id="WebFiles" />
      <ComponentRef Id="ConfigFile" />
    </Feature>
  </Product>
</Wix>
"@

$WixFile = Join-Path $Stage "airunning.wxs"
Set-Content -Path $WixFile -Value $WixSrc -Encoding UTF8

# 编译
if (-not (Get-Command candle -ErrorAction SilentlyContinue)) {
    throw "WiX Toolset 未安装。请先安装 WiX 3.x 并把 candle/light 加入 PATH"
}

$Candle = (Get-Command candle).Source
$Light = (Get-Command light).Source

if (-not (Test-Path $OutputDir)) { New-Item -ItemType Directory $OutputDir | Out-Null }
$Msi = Join-Path $Root $OutputDir "airunning-$Version-$Arch.msi"

& $Candle -out "$Stage\" -arch $Arch "$WixFile"
& $Light -out $Msi -sval -ext WixUIExtension "$Stage\airunning.wixobj"

Write-Host "✓ MSI 已生成: $Msi"
