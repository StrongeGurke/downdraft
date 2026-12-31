; A double click installs right away and opens the app. There is nothing to
; decide: it installs for the current user, and everything else can be changed
; in the app. "/D=<folder>" on the command line chooses another folder.

; This hook sits where all variables of the template are already known.
!macro NSIS_HOOK_PREFINISHPAGE
  Var OneClick
  !define MUI_CUSTOMFUNCTION_GUIINIT StartAtOnce
  Function StartAtOnce
    ${If} $PassiveMode <> 1
      StrCpy $OneClick 1
      StrCpy $PassiveMode 1
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $OneClick = 1
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; What the app has registered while it was running.
    DeleteRegKey HKCU "Software\Mozilla\NativeMessagingHosts\io.github.strongegurke.downdraft"
    DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\io.github.strongegurke.downdraft"
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\io.github.strongegurke.downdraft"
    DeleteRegKey HKCU "Software\Classes\Downdraft.File"
    DeleteRegKey HKCU "Software\Classes\Downdraft.Magnet"
    DeleteRegValue HKCU "Software\RegisteredApplications" "Downdraft"
    DeleteRegKey HKCU "Software\Downdraft\Capabilities"
    DeleteRegKey /ifempty HKCU "Software\Downdraft"
  ${EndIf}
!macroend
