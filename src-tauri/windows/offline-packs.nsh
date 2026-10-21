; Preserve legacy bundled packs BEFORE the old uninstaller can remove them.
; Called from PageLeaveReinstall in the pinned custom template, including
; silent/passive upgrade paths. Never delete or modify the original pack.
!include "LogicLib.nsh"
!ifndef KELIOS_PACK_STORAGE
  !define KELIOS_PACK_STORAGE "$APPDATA\com.s4lud.kelios\speech-packs"
!endif

!macro KELIOS_PRESERVE_ONE_PACK SOURCE PACK
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $0 $INSTDIR
  StrCpy $1 "${KELIOS_PACK_STORAGE}\${PACK}"
  ${If} ${FileExists} "$0\resources\${SOURCE}\bundle.json"
  ${AndIfNot} ${FileExists} "$1\bundle.json"
    ${If} ${FileExists} "$1\*"
      MessageBox MB_ICONSTOP "An incomplete ${PACK} pack folder already exists. No existing files were changed. Resolve it before upgrading." /SD IDOK
      Abort
    ${EndIf}
    System::Call 'kernel32::GetCurrentProcessId() i.r2'
    StrCpy $3 "${KELIOS_PACK_STORAGE}\.legacy-${PACK}-$2"
    ${If} ${FileExists} "$3\*"
      MessageBox MB_ICONSTOP "A previous pack migration is incomplete. The old installation was not removed." /SD IDOK
      Abort
    ${EndIf}
    ClearErrors
    CreateDirectory "$3"
    CopyFiles /SILENT "$0\resources\${SOURCE}\*" "$3"
    ${If} ${Errors}
      ; This exact staging directory was created by this invocation only.
      RMDir /r "$3"
      MessageBox MB_ICONSTOP "Cannot preserve the offline ${PACK} pack. Free disk space and retry. Your existing installation has not been removed." /SD IDOK
      Abort
    ${EndIf}
    ${IfNot} ${FileExists} "$3\bundle.json"
      RMDir /r "$3"
      Abort
    ${EndIf}
    ClearErrors
    Rename "$3" "$1"
    ${If} ${Errors}
      RMDir /r "$3"
      MessageBox MB_ICONSTOP "Cannot activate the preserved ${PACK} pack. Your existing installation has not been removed." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro KELIOS_PRESERVE_LEGACY_PACKS
  !insertmacro KELIOS_PRESERVE_ONE_PACK "voice" "kokoro"
  !insertmacro KELIOS_PRESERVE_ONE_PACK "speech" "captions"
!macroend
