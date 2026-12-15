; Runs inside Hindsight's installer (also during auto-updates).

; The install page's "done" heading: "Installation Complete", or for an update
; "Hindsight is updated" (set in the pre-install hook below; the page reads it when done).
Var HsDoneTitle
Var HsDoneText
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "$HsDoneTitle"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "$HsDoneText"

!macro NSIS_HOOK_PREINSTALL
  ; An update (Hindsight starts the installer with /UPDATE) says so, instead of
  ; "Installing", on the page and in the window's title.
  StrCpy $HsDoneTitle "$(MUI_TEXT_FINISH_TITLE)"
  StrCpy $HsDoneText "$(MUI_TEXT_FINISH_SUBTITLE)"
  ${If} $UpdateMode = 1
    !insertmacro MUI_HEADER_TEXT "Updating ${PRODUCTNAME}" "Please wait while ${PRODUCTNAME} updates to ${VERSION}."
    SendMessage $HWNDPARENT ${WM_SETTEXT} 0 "STR:Updating ${PRODUCTNAME}"
    StrCpy $HsDoneTitle "${PRODUCTNAME} is updated"
    StrCpy $HsDoneText "Version ${VERSION} is ready."
  ${EndIf}
  ; Stop Hindsight's helper tools still running from this folder (for example an
  ; ffmpeg left behind by a crash, or one still making a scrub copy as the app
  ; closed), or their files can't be replaced and the update fails halfway with
  ; "Error opening file for writing". Clips cut off this way are finished on next start.
  ;
  ; The installer is 32-bit, so this PowerShell is too: Get-Process can't see a 64-bit
  ; program's path from there (it comes back empty and nothing matched), so the path
  ; comes from WMI. It looks for up to ~5 s, in case the closing app starts one more.
  nsExec::Exec `powershell -NoProfile -NonInteractive -Command "for ($$i = 0; $$i -lt 10; $$i++) { $$left = @(Get-CimInstance Win32_Process | Where-Object { $$_.Name -in 'ffmpeg.exe','ffprobe.exe','PresentMon.exe' -and ($$_.ExecutablePath -like '$INSTDIR\*' -or $$_.ExecutablePath -like '\\?\$INSTDIR\*') }); if ($$left.Count -eq 0 -and $$i -ge 2) { break }; $$left | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }; Start-Sleep -Milliseconds 500 }"`
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Moving from the old name: Hindsight used to install as "Rewind" (in
  ; %LOCALAPPDATA%\Rewind, as rewind.exe). Remove that copy so there aren't two
  ; apps starting with Windows. Its uninstaller, run silently, never deletes
  ; app data, and settings, caches and clips live elsewhere anyway (under
  ; com.rewind.app, which hasn't changed, and the clips folder).
  ${If} ${FileExists} "$LOCALAPPDATA\Rewind\uninstall.exe"
  ${AndIf} "$INSTDIR" != "$LOCALAPPDATA\Rewind"
    nsExec::Exec `taskkill /F /IM rewind.exe`
    Pop $0
    ExecWait `"$LOCALAPPDATA\Rewind\uninstall.exe" /S _?=$LOCALAPPDATA\Rewind`
    Delete "$LOCALAPPDATA\Rewind\uninstall.exe"
    RMDir "$LOCALAPPDATA\Rewind"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Rewind"
  ${EndIf}

  ; Windows keeps old shortcut icons in its icon cache: refresh it so the new
  ; logo shows in the Start menu and taskbar without signing out.
  nsExec::Exec `"$SYSDIR\ie4uinit.exe" -show`
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Downloaded updates are kept in an "updates" folder here: remove it with the app.
  RMDir /r "$INSTDIR\updates"
!macroend
