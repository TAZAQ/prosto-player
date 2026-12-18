Unicode true
RequestExecutionLevel user
Name "Prosto Player"
InstallDir "$LOCALAPPDATA\Programs\Prosto Player"
OutFile "../dist/prosto-player-${VERSION}-windows-x64.exe"
SetCompressor /SOLID lzma
AllowSkipFiles off

!include LogicLib.nsh
!include WordFunc.nsh
!define MUI_ICON "../assets/icon.ico"
!include MUI2.nsh
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
LangString ClosePlayer ${LANG_ENGLISH} "Close Prosto Player and retry."
LangString ClosePlayer ${LANG_RUSSIAN} "Закройте Prosto Player и повторите попытку."

!define CAP "Software\ProstoPlayer\Capabilities"
!define APP "Software\Classes\Applications\prosto-player.exe"
!define PROGID "ProstoPlayer.Media"
!define TYPE "Software\Classes\${PROGID}"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\ProstoPlayer"
!define EXTENSIONS "3g2 3gp asf avi divx flv m2ts m4v mkv mov mp4 mpeg mpg mts ogv ts vob webm wmv aac ac3 aiff alac ape dts flac m4a m4b mka mp2 mp3 oga ogg opus wav weba wma wv m3u m3u8 pls"

!macro Associations action
  ${WordFind} "${EXTENSIONS}" " " "#" $0
  ${For} $1 1 $0
    ${WordFind} "${EXTENSIONS}" " " "+$1" $2
    !if "${action}" == "register"
      WriteRegStr HKCU "${CAP}\FileAssociations" ".$2" "${PROGID}"
      WriteRegStr HKCU "${APP}\SupportedTypes" ".$2" ""
      WriteRegStr HKCU "Software\Classes\.$2\OpenWithProgids" "${PROGID}" ""
    !else
      DeleteRegValue HKCU "Software\Classes\.$2\OpenWithProgids" "${PROGID}"
      DeleteRegKey /ifempty HKCU "Software\Classes\.$2\OpenWithProgids"
      DeleteRegKey /ifempty HKCU "Software\Classes\.$2"
    !endif
  ${Next}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Section
  SetRegView 64
  SetOutPath "$INSTDIR"
  File "${BINARY}"
  File "${MPV}/libmpv-2.dll"
  File "../assets/icon.ico"
  File "../LICENSE"
  Delete "$INSTDIR\Inter-LICENSE.txt" ; clean up previous installations
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Prosto Player.lnk" "$INSTDIR\prosto-player.exe" "" "$INSTDIR\icon.ico"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Prosto Player"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${CAP}" "ApplicationName" "Prosto Player"
  WriteRegStr HKCU "${CAP}" "ApplicationDescription" "Audio and video player"
  WriteRegStr HKCU "${CAP}" "ApplicationIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "Software\RegisteredApplications" "Prosto Player" "${CAP}"

  WriteRegStr HKCU "${TYPE}" "" "Prosto Player"
  WriteRegStr HKCU "${TYPE}\DefaultIcon" "" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${TYPE}\shell\open" "MultiSelectModel" "Player"
  WriteRegStr HKCU "${TYPE}\shell\open\command" "" '"$INSTDIR\prosto-player.exe" "%1"'
  WriteRegStr HKCU "${APP}" "FriendlyAppName" "Prosto Player"
  WriteRegStr HKCU "${APP}\DefaultIcon" "" "$INSTDIR\prosto-player.exe,0"
  WriteRegStr HKCU "${APP}\shell\open" "MultiSelectModel" "Player"
  WriteRegStr HKCU "${APP}\shell\open\command" "" '"$INSTDIR\prosto-player.exe" "%1"'
  !insertmacro Associations register
SectionEnd

Section "Uninstall"
  SetRegView 64
  ClearErrors
  Delete "$INSTDIR\prosto-player.exe"
  Delete "$INSTDIR\libmpv-2.dll"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "$(ClosePlayer)"
    Abort
  ${EndIf}

  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Prosto Player"
  DeleteRegKey HKCU "${CAP}"
  DeleteRegKey /ifempty HKCU "Software\ProstoPlayer"
  DeleteRegKey HKCU "${TYPE}"
  DeleteRegKey HKCU "${APP}"
  !insertmacro Associations unregister
  Delete "$SMPROGRAMS\Prosto Player.lnk"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
