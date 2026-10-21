Unicode true
SilentInstall silent
RequestExecutionLevel user
Name "Kelios pack migration test only"
!ifndef KELIOS_TEST_OUTPUT
  !error "Set KELIOS_TEST_OUTPUT to an isolated target directory"
!endif
OutFile "${KELIOS_TEST_OUTPUT}"
!define KELIOS_PACK_STORAGE "$EXEDIR\data"
!include "..\..\src-tauri\windows\offline-packs.nsh"
Section
  StrCpy $INSTDIR "$EXEDIR\legacy"
  !insertmacro KELIOS_PRESERVE_LEGACY_PACKS
SectionEnd
