; Installer hooks of Hangar Note (ADR 0012), included by Tauri's NSIS template through
; bundle > windows > nsis > installerHooks in tauri.conf.json. They add a second Start menu
; shortcut, "New note", that starts `hangar-note.exe new`: pinned to the taskbar, one click opens
; a new sticky note with the cursor in it.
;
; The macros are expanded where the template inserts the hooks, so they may use what the template
; defines after this file (PRODUCTNAME, BUNDLEID, STARTMENUFOLDER, the COM and shortcut macros,
; the languages). Only ASCII here, so the file reads the same in any code page.
;
; The shortcut gets an AppUserModelID of its own, the bundle identifier plus ".new": with the
; app's ID the taskbar would take it for a second pin of the app. The app sets the bundle
; identifier for its process (src-tauri/src/jumplist.rs), so its windows stay with the app's pin.

!macro HN_NEW_NOTE_DIR out
  !if "${STARTMENUFOLDER}" != ""
    StrCpy ${out} "$SMPROGRAMS\$AppStartMenuFolder"
  !else
    StrCpy ${out} "$SMPROGRAMS"
  !endif
!macroend

; The name in the installer's language; the uninstaller removes both.
!macro HN_NEW_NOTE_NAME out
  ${If} $LANGUAGE == ${LANG_GERMAN}
    StrCpy ${out} "Neue Notiz (${PRODUCTNAME})"
  ${Else}
    StrCpy ${out} "New note (${PRODUCTNAME})"
  ${EndIf}
!macroend

; The template's SetLnkAppUserModelId with an ID of choice instead of BUNDLEID.
!macro HN_SET_LINK_APP_ID shortcut id
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${id}") i.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'

        System::Call 'Oleaut32::SysFreeString($3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${shortcut}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Removes a shortcut only when it starts this installation's program, unpinned first.
!macro HN_REMOVE_LINK shortcut
  !insertmacro IsShortcutTarget "${shortcut}" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "${shortcut}"
    Delete "${shortcut}"
  ${EndIf}
!macroend

; Created on every install and once by the first update that brings it (the updater runs the
; installer with /UPDATE, so an existing installation would never get it otherwise); never with
; /NS. The value NewNoteShortcutOffered under the product's key remembers that once, so a shortcut
; the person deleted stays deleted across later updates (ADR 0012). A file of that name that starts another program is left
; alone. One of the other language's name that starts this program is updated in place, so an
; installer in another language never leaves two of them (nor drops a pin of the first).
!macro NSIS_HOOK_POSTINSTALL
  ${If} $NoShortcutMode <> 1
  ClearErrors
  ReadRegDWORD $R5 HKCU "${MANUPRODUCTKEY}" "NewNoteShortcutOffered"
  ${If} $UpdateMode <> 1
  ${OrIf} $R5 <> 1
    !insertmacro HN_NEW_NOTE_DIR $R8
    !insertmacro HN_NEW_NOTE_NAME $R9
    StrCpy $R9 "$R8\$R9.lnk"
    ${If} $LANGUAGE == ${LANG_GERMAN}
      StrCpy $R6 "$R8\New note (${PRODUCTNAME}).lnk"
    ${Else}
      StrCpy $R6 "$R8\Neue Notiz (${PRODUCTNAME}).lnk"
    ${EndIf}
    ${If} ${FileExists} "$R6"
      !insertmacro IsShortcutTarget "$R6" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $R7
      ${If} $R7 = 1
        StrCpy $R9 "$R6"
      ${EndIf}
    ${EndIf}
    StrCpy $R7 1
    ${If} ${FileExists} "$R9"
      !insertmacro IsShortcutTarget "$R9" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $R7
    ${EndIf}
    ${If} $R7 = 1
      CreateDirectory "$R8"
      CreateShortcut "$R9" "$INSTDIR\${MAINBINARYNAME}.exe" "new" "$INSTDIR\${MAINBINARYNAME}.exe" 0
      !insertmacro HN_SET_LINK_APP_ID "$R9" "${BUNDLEID}.new"
    ${EndIf}
    WriteRegDWORD HKCU "${MANUPRODUCTKEY}" "NewNoteShortcutOffered" 1
  ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !if "${STARTMENUFOLDER}" != ""
      !insertmacro MUI_STARTMENU_GETFOLDER Application $AppStartMenuFolder
    !endif
    !insertmacro HN_NEW_NOTE_DIR $R8
    !insertmacro HN_REMOVE_LINK "$R8\Neue Notiz (${PRODUCTNAME}).lnk"
    !insertmacro HN_REMOVE_LINK "$R8\New note (${PRODUCTNAME}).lnk"
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "NewNoteShortcutOffered"
    !if "${STARTMENUFOLDER}" != ""
      RMDir "$R8"
    !endif
  ${EndIf}
!macroend
