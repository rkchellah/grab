; What Grab's installer does beyond Tauri's own, with the hooks of
; https://v2.tauri.app/distribute/windows-installer/#using-installer-hooks
;
; Connect Chrome writes a registry key, named after Grab's identifier, that
; points at a manifest in Grab's data folder (src/browser/register.rs).

; The defines are read where the macros are used, after BUNDLEID is defined.
!define GRAB_CHROME_HOST "Software\Google\Chrome\NativeMessagingHosts\${BUNDLEID}"
!define GRAB_CHROME_MANIFEST "$LOCALAPPDATA\${BUNDLEID}\chrome-host.json"

; Installing over an older Grab can run its uninstaller first, and not marked as
; an update (includes/pages/reinstall.nsh in tauri-bundler), which takes the key
; away. The manifest is there for as long as Chrome is connected, so the key is
; written again from it.
!macro NSIS_HOOK_POSTINSTALL
  ${If} ${FileExists} "${GRAB_CHROME_MANIFEST}"
    WriteRegStr HKCU "${GRAB_CHROME_HOST}" "" "${GRAB_CHROME_MANIFEST}"
  ${EndIf}
!macroend

; After the files, so that a cancelled uninstall leaves Chrome connected.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${GRAB_CHROME_HOST}"
  ${EndIf}
!macroend
