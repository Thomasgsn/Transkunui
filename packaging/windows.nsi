Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "StrFunc.nsh"
${StrStr}

!define VERSION "0.2.0"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TranskunUI"
!define SRC "..\.native\package"
!define CUDA_HASH "dc6f6c6e7d7eed20c687fc189754a6ea6bf2da9c64eff59fd6753b80ed4bca05"
Name "Transkun UI"
OutFile "..\dist\TranskunUI-${VERSION}-Windows-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Transkun UI"
InstallDirRegKey HKCU "${APPKEY}" "InstallLocation"
Icon "transkun.ico"
UninstallIcon "transkun.ico"
VIProductVersion "0.2.0.0"
VIAddVersionKey "ProductName" "Transkun UI"
VIAddVersionKey "FileDescription" "Transkun UI Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Transkun UI contributors"
SetCompressor /SOLID lzma
SetCompressorDictSize 16
ShowInstDetails show
Var Launcher
Var Portable

!define MUI_ICON "transkun.ico"
!define MUI_UNICON "transkun.ico"
!define MUI_FINISHPAGE_RUN "$Launcher"
!define MUI_FINISHPAGE_RUN_TEXT "Open Transkun UI"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Transkun UI and offline CPU engine" Base
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${SRC}\2.0.pt"
  File "..\TRANSKUN-LICENSE.txt"
  File /oname=PyTorch-LICENSE.txt "${SRC}\LICENSE"
  File /oname=PyTorch-NOTICE.txt "${SRC}\NOTICE"
  SetOutPath "$INSTDIR\cpu"
  File "${SRC}\cpu\*.dll"
  File "${SRC}\cpu\TranskunUI.exe"
  StrCpy $Launcher "$INSTDIR\cpu\TranskunUI.exe"
SectionEnd

Section /o "NVIDIA acceleration (2.7 GiB download)" GPU
  AddSize 7200000
  SetOutPath "$INSTDIR\cuda"
  DetailPrint "Downloading the CUDA 12.8 runtime from PyTorch..."
  nsExec::ExecToLog '"$WINDIR\Sysnative\curl.exe" --fail --location --retry 2 --silent --show-error "https://download.pytorch.org/whl/cu128/torch-2.9.0%2Bcu128-cp311-cp311-win_amd64.whl" -o "$INSTDIR\cuda\runtime.zip"'
  Pop $0
  StrCmp $0 0 +2
    Goto gpu_failed
  DetailPrint "Checking the runtime SHA-256..."
  nsExec::ExecToStack '"$WINDIR\Sysnative\certutil.exe" -hashfile "$INSTDIR\cuda\runtime.zip" SHA256'
  Pop $0
  Pop $1
  StrCmp $0 0 +2
    Goto gpu_failed
  ${StrStr} $2 $1 "${CUDA_HASH}"
  StrCmp $2 "" gpu_failed
  DetailPrint "Extracting the NVIDIA libraries..."
  nsExec::ExecToLog '"$WINDIR\Sysnative\tar.exe" -xf "$INSTDIR\cuda\runtime.zip" -C "$INSTDIR\cuda" --strip-components 2 "torch/lib/*.dll"'
  Pop $0
  StrCmp $0 0 +2
    Goto gpu_failed
  IfFileExists "$INSTDIR\cuda\torch_cuda.dll" gpu_ready gpu_failed
  gpu_failed:
    MessageBox MB_OK|MB_ICONEXCLAMATION "NVIDIA setup failed. The CPU version will still be installed. Check your connection and free space before trying again." /SD IDOK
    Goto gpu_done
  gpu_ready:
  File "${SRC}\cuda\TranskunUI.exe"
  File "${SRC}\cpu\*140*.dll"
  StrCpy $Launcher "$INSTDIR\cuda\TranskunUI.exe"
  gpu_done:
  Delete "$INSTDIR\cuda\runtime.zip"
SectionEnd

Section -Register
  SetOutPath "$INSTDIR"
  StrCmp $Portable 1 done
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${APPKEY}" "DisplayName" "Transkun UI"
  WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$Launcher"
  WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
  CreateShortcut "$SMPROGRAMS\Transkun UI.lnk" "$Launcher"
  CreateShortcut "$DESKTOP\Transkun UI.lnk" "$Launcher"
  done:
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${Base} "Includes the desktop app and piano model. Works offline with Microsoft Edge WebView2."
  !insertmacro MUI_DESCRIPTION_TEXT ${GPU} "Optional for NVIDIA GPUs with a CUDA 12.8 compatible driver. Requires internet and 7 GB of free space during setup."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Transkun UI requires 64-bit Windows."
    Abort
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/PORTABLE" $1
  ${IfNot} ${Errors}
    StrCpy $Portable 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/GPU" $1
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${GPU}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Delete "$DESKTOP\Transkun UI.lnk"
  Delete "$SMPROGRAMS\Transkun UI.lnk"
  Delete "$INSTDIR\2.0.pt"
  Delete "$INSTDIR\TRANSKUN-LICENSE.txt"
  Delete "$INSTDIR\PyTorch-LICENSE.txt"
  Delete "$INSTDIR\PyTorch-NOTICE.txt"
  Delete "$INSTDIR\cpu\TranskunUI.exe"
  Delete "$INSTDIR\cuda\TranskunUI.exe"
  !include "..\.native\package\remove-libs.nsh"
  RMDir "$INSTDIR\cpu"
  RMDir "$INSTDIR\cuda"
  DeleteRegKey HKCU "${APPKEY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
