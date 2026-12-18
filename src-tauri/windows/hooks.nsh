!macro NSIS_HOOK_PREINSTALL
  ; Stop and remove any previous IBRProxyService instance before overwriting binaries
  IfFileExists "$INSTDIR\ibr-proxy-service.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\ibr-proxy-service.exe" uninstall'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Register and start IBRProxyService once during per-machine installation (1 UAC prompt total)
  IfFileExists "$INSTDIR\ibr-proxy-service.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\ibr-proxy-service.exe" install'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Cleanly stop tunnel, remove ibr-tun routes, and unregister Windows Service on uninstall
  IfFileExists "$INSTDIR\ibr-proxy-service.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\ibr-proxy-service.exe" uninstall'
!macroend
