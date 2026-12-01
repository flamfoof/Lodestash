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
; Each agent destination's own token (ADR-0043) is a credential of its own, target
; "mcp_destination_token.<id>.Lodestash" (secrets.rs, OsVault). The ids are the person's (1-32 of
; A-Z a-z 0-9 - _), so the hook cannot name them: it lists the generic credentials whose target
; starts with the prefix - CredEnumerateW's filter takes one trailing "*" - and deletes each whose
; target also ends with the service's suffix.
!define LODESTASH_CREDENTIAL_DESTINATION_PREFIX "mcp_destination_token."
!define LODESTASH_CREDENTIAL_SERVICE_SUFFIX ".Lodestash"
; CredDeleteW's type for a generic credential (wincred.h CRED_TYPE_GENERIC).
!define LODESTASH_CRED_TYPE_GENERIC 1

; Delete every generic credential whose target starts with PREFIX and ends with SUFFIX. Every
; register it uses is put back. scripts/nsis-hooks.test.mjs runs it, built, against credentials of
; its own (never these names).
!macro LODESTASH_DELETE_CREDENTIALS PREFIX SUFFIX
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  StrCpy $1 0
  System::Call 'advapi32::CredEnumerateW(w "${PREFIX}*", i 0, *i .r1, *p .r2) i .r0'
  ${If} $0 <> 0
    StrLen $8 "${SUFFIX}"
    IntOp $8 0 - $8
    StrCpy $3 0
    ${DoWhile} $3 < $1
      ; The array holds one PCREDENTIALW per credential; TargetName follows Flags and Type.
      IntOp $4 $3 * ${NSIS_PTR_SIZE}
      IntPtrOp $5 $2 + $4
      System::Call '*$5(p .r6)'
      System::Call '*$6(i, i, p .r7)'
      System::Call 'kernel32::lstrcpynW(w .r9, p r7, i ${NSIS_MAX_STRLEN}) p'
      StrCpy $4 $9 "" $8
      ${If} $4 == "${SUFFIX}"
        System::Call 'advapi32::CredDeleteW(w r9, i ${LODESTASH_CRED_TYPE_GENERIC}, i 0) i'
      ${EndIf}
      IntOp $3 $3 + 1
    ${Loop}
    System::Call 'advapi32::CredFree(p r2)'
  ${EndIf}
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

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
    !insertmacro LODESTASH_DELETE_CREDENTIALS "${LODESTASH_CREDENTIAL_DESTINATION_PREFIX}" "${LODESTASH_CREDENTIAL_SERVICE_SUFFIX}"
  ${EndIf}
!macroend
