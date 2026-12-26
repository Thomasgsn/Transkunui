# Run after setup.cmd. Pass local paths to both unpacked LibTorch runtimes.
param(
    [Parameter(Mandatory)] [string] $CpuTorch,
    [Parameter(Mandatory)] [string] $CudaTorch,
    [Parameter(Mandatory)] [string] $Crt,
    [Parameter(Mandatory)] [string] $MakeNsis,
    [Parameter(Mandatory)] [string] $CpuArchive
)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$stage = Join-Path $PWD '.native\package'
$cpu = Join-Path $stage 'cpu'
$cuda = Join-Path $stage 'cuda'
New-Item -ItemType Directory -Force $cpu, $cuda, 'dist' | Out-Null
if ((Get-FileHash $CpuArchive).Hash -ne '389e1e0b8083fd355f7caf5ba82356b5e01c318998bd575dbf2285a0d8137089') {
    throw 'Expected the PyTorch 2.9.0 CPU archive from setup.cmd'
}
if ((Get-FileHash .native/2.0.pt).Hash -ne '50A80010EFFC2A59FFCD068A95CD2B29BD7F23A27A3515BC3CCD209C89A3D44C') {
    throw 'Unexpected checkpoint'
}
tar.exe -xf $CpuArchive -C $stage --strip-components 1 'torch-2.9.0+cpu.dist-info/LICENSE' 'torch-2.9.0+cpu.dist-info/NOTICE'
if ($LASTEXITCODE) {throw 'Missing PyTorch notices'}
Copy-Item .native/2.0.pt $stage
foreach ($file in 'c10.dll','libiomp5md.dll','torch.dll','torch_cpu.dll','libiompstubs5md.dll','uv.dll','shm.dll') {
    Copy-Item "$CpuTorch\lib\$file" $cpu
}
Copy-Item "$Crt\*.dll" $cpu

function Build-TranskunDesktop($TorchDir, $Output) {
    $env:LIBTORCH = (Resolve-Path $TorchDir).Path
    cargo build --locked --release
    if ($LASTEXITCODE) {throw 'Desktop build failed'}
    Copy-Item target/release/transkunui.exe "$Output\TranskunUI.exe"
}
Build-TranskunDesktop $CpuTorch $cpu
Build-TranskunDesktop $CudaTorch $cuda

# Uninstall only the specific library names shipped with each build.
$lines = @(Get-ChildItem "$cpu\*.dll" | ForEach-Object {'Delete "$INSTDIR\cpu\'+$_.Name+'"'})
$lines += @(Get-ChildItem "$CudaTorch\lib\*.dll","$cpu\*140*.dll" | ForEach-Object {'Delete "$INSTDIR\cuda\'+$_.Name+'"'})
$lines | Set-Content "$stage\remove-libs.nsh" -Encoding ascii
& $MakeNsis /V3 packaging/windows.nsi
if ($LASTEXITCODE) {throw 'NSIS packaging failed'}
Get-FileHash dist/TranskunUI-0.2.0-Windows-x64.exe
