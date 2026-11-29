; Starts Speaking To Me at the end of the installation, with the user's rights.
!macro NSIS_HOOK_POSTINSTALL
  nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--show"
!macroend
