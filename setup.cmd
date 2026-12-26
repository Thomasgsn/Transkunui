@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul || (echo Install Rust with rustup first. & exit /b 1)
if not exist .native mkdir .native
set "LIBTORCH=%CD%\.native\torch"
set "PATH=%LIBTORCH%\lib;%PATH%"
set "backend=cpu"
where nvidia-smi >nul 2>nul && set "backend=cu128"
if /i "%~1"=="cpu" set "backend=cpu"
if /i "%~1"=="cuda" set "backend=cu128"
if exist "%LIBTORCH%\lib\torch_cpu.dll" (
    if exist "%LIBTORCH%\lib\torch_cuda.dll" (
        if not "%backend%"=="cu128" goto mismatch
    ) else (
        if not "%backend%"=="cpu" goto mismatch
    )
    goto model
)
set "hash=389e1e0b8083fd355f7caf5ba82356b5e01c318998bd575dbf2285a0d8137089"
if "%backend%"=="cu128" set "hash=dc6f6c6e7d7eed20c687fc189754a6ea6bf2da9c64eff59fd6753b80ed4bca05"
echo Downloading LibTorch 2.9.0 for %backend%...
set "url=https://download.pytorch.org/whl/%backend%/torch-2.9.0%%2B%backend%-cp311-cp311-win_amd64.whl"
call :fetch torch.zip %hash% || exit /b 1
tar.exe -xf .native\torch.zip -C .native "torch/include/*" "torch/lib/*" || exit /b 1

:model
if exist .native\2.0.pt goto bindings
echo Downloading the Transkun checkpoint...
set "url=https://files.pythonhosted.org/packages/a2/1f/1e04ac0f04583d593ecca935270401404ad45e88c9db7b249b67bde20a1b/transkun-2.0.1-py3-none-any.whl"
call :fetch model.zip 7d7f5bf88b0d21f7da0415b089cff3bcbcbdda04e1a3c9719964947942c859fe || exit /b 1
tar.exe -xf .native\model.zip -C .native --strip-components 2 transkun/pretrained/2.0.pt || exit /b 1

:bindings
if exist .native\wasm-bindgen.exe goto build
set "tool=wasm-bindgen-0.2.131-x86_64-pc-windows-msvc"
set "url=https://github.com/wasm-bindgen/wasm-bindgen/releases/download/0.2.131/%tool%.tar.gz"
call :fetch bind.tar.gz 35616827d8492f35aaca103a83ef0fe8a8f6b09b0f3996b892a79b80e5aebae2 || exit /b 1
tar.exe -xf .native\bind.tar.gz -C .native --strip-components 1 "%tool%/wasm-bindgen.exe" || exit /b 1

:build
rustup target add wasm32-unknown-unknown || exit /b 1
cargo build --locked --release --manifest-path web/Cargo.toml --target wasm32-unknown-unknown || exit /b 1
.native\wasm-bindgen.exe web/target/wasm32-unknown-unknown/release/ui.wasm --target web --out-dir web/pkg --no-typescript || exit /b 1
cargo build --locked --release || exit /b 1
echo Ready. Run Start.cmd to open Transkun UI.
exit /b 0

:fetch
curl.exe --fail --location --retry 3 --silent --show-error "%url%" -o ".native\%~1" || exit /b 1
certutil.exe -hashfile ".native\%~1" SHA256 | findstr.exe /i /x "%~2" >nul || (echo Checksum mismatch. & exit /b 1)
exit /b 0

:mismatch
echo A different LibTorch build is installed. See the README for switching builds.
exit /b 1
