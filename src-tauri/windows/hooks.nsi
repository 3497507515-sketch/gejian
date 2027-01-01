; 格间 Gejian NSIS 安装/卸载钩子
; 卸载时清理开机自启注册表项（含旧名称 launchpad-rust 残留），保留用户数据目录（%APPDATA%\com.caiyudawang.gejian）

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "gejian"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "launchpad-rust"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "gejian"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "launchpad-rust"
  DeleteRegValue HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Run" "gejian"
  DeleteRegValue HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Run" "launchpad-rust"
  DeleteRegValue HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "gejian"
  DeleteRegValue HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "launchpad-rust"
!macroend
