; makensis -DBIN=<absolute directory> -DOUTPUT=<absolute exe> -DBITS=32|64 ExoFlow.nsi
Unicode true
!if ${BITS} == 64
Target amd64-unicode
!else if ${BITS} != 32
!error "Expected 32 or 64"
!endif
Name "ExoFlow Agent (${BITS}-bit)"
OutFile "${OUTPUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\ExoFlow-${BITS}"
SetCompressor /SOLID lzma
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ExoFlow-${BITS}"
Section
  SetOutPath "$INSTDIR"
  File "${BIN}/exoflow-app.exe"
  File "${BIN}/exoflow-tui.exe"
  File "../../LICENSE"
  File "../../exoflow-app/assets/fonts/*.LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\ExoFlow Agent (${BITS}-bit).lnk" "$INSTDIR\exoflow-app.exe"
  WriteRegStr HKCU "${REGKEY}" "DisplayName" "ExoFlow Agent (${BITS}-bit)"
  WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\exoflow-app.exe"
  WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  Delete "$SMPROGRAMS\ExoFlow Agent (${BITS}-bit).lnk"
  DeleteRegKey HKCU "${REGKEY}"
  Delete "$INSTDIR\exoflow-app.exe"
  Delete "$INSTDIR\exoflow-tui.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Roboto.LICENSE"
  Delete "$INSTDIR\Material.LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
