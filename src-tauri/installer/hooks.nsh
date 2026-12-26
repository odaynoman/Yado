; Takes Yado Notch out of Claude Code's settings before the program goes away.
; An update runs the uninstaller too, and must leave the link in place.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --claude-disconnect'
  ${EndIf}
!macroend
