@echo off
:: LinMgr dev launcher
:: Sets up the VS 2026 + Rust environment, then starts the Tauri dev server.
:: Run this as Administrator (required for raw PhysicalDrive access).

set "BASE=C:\Program Files\Microsoft Visual Studio\18\Community\SDK\ScopeCppSDK\vc15"
set "MSVC_BIN=C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\MSVC\14.51.36231\bin\Hostx64\x64"
set "CARGO_BIN=C:\Users\conta\.cargo\bin"

set "PATH=%MSVC_BIN%;%BASE%\SDK\bin;%CARGO_BIN%;%PATH%"
set "LIB=%BASE%\VC\lib;%BASE%\SDK\lib"
set "INCLUDE=%BASE%\SDK\include\um;%BASE%\SDK\include\shared;%BASE%\SDK\include\ucrt;%BASE%\VC\include"

cd /d "%~dp0"
npx tauri dev
