; Po odinstalowaniu nie zostają: start z systemem, nazwa w powiadomieniach i poprzednia wersja programu.
!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\gwarek.old"
  Delete "$INSTDIR\gwarek.new"
!macroend
!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Gwarek"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\dev.gwarek.Gwarek"
!macroend
