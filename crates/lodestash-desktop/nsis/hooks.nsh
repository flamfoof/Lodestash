; Lodestash's hooks into Tauri's NSIS installer (tauri.conf.json, bundle.windows.nsis.installerHooks).
; What install and uninstall do, and why: crates/lodestash-desktop/README.md, "Install and uninstall".
; The rules below are checked by scripts/release.test.mjs; change them together.

; ---------------------------------------------------------------------------------------------
; The person's data. Tauri's "Delete the application data" box removes only the folders named
; after the bundle identifier (dev.flamfoof.lodestash: the window's webview profile and remembered
; size). Lodestash's own data lives under its product name instead
; (crates/lodestash-engine/src/paths.rs, config.rs, models.rs):
;   %APPDATA%\Lodestash       catalog.db and its backups, config.json, models\, runtime\
;   %LOCALAPPDATA%\Lodestash  thumbs\, workspace\, engine.json, logs\ (crates/lodestash-log)
; and its secrets in Windows Credential Manager (crates/lodestash-engine/src/secrets.rs: the
; `keyring` crate's generic credentials, target "<user>.<service>", service "Lodestash").
!define LODESTASH_DATA_DIR "Lodestash"
!define LODESTASH_CREDENTIAL_API_KEY "api_key.Lodestash"
!define LODESTASH_CREDENTIAL_MCP_TOKEN "mcp_http_token.Lodestash"
; CredDeleteW's type for a generic credential (wincred.h CRED_TYPE_GENERIC).
!define LODESTASH_CRED_TYPE_GENERIC 1

; lodestash-mcp.exe is installed beside the app, and an MCP host (Claude Code, Codex) may be
; running it. Like the app itself, it must not be running while its file is replaced or removed:
; offer to close it, as the template does for the app.
!macro NSIS_HOOK_PREINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\lodestash-mcp.exe" "Lodestash MCP server"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\lodestash-mcp.exe" "Lodestash MCP server"
!macroend

; Only when the person ticked "Delete the application data" on the uninstaller's confirm page (the
; box starts unticked, and a silent uninstall never shows it) and this is not an update's
; uninstall: then Lodestash's own folders and credentials go too. Otherwise the catalog - the
; person's tags, confirmations and collections - survives, and a reinstall picks it up.
; Files copied into Unity projects are the person's and are never touched.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$APPDATA\${LODESTASH_DATA_DIR}"
    RmDir /r "$LOCALAPPDATA\${LODESTASH_DATA_DIR}"
    System::Call 'advapi32::CredDeleteW(w "${LODESTASH_CREDENTIAL_API_KEY}", i ${LODESTASH_CRED_TYPE_GENERIC}, i 0) i .r0'
    System::Call 'advapi32::CredDeleteW(w "${LODESTASH_CREDENTIAL_MCP_TOKEN}", i ${LODESTASH_CRED_TYPE_GENERIC}, i 0) i .r0'
  ${EndIf}
!macroend
