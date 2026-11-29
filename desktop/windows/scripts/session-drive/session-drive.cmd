@echo off
rem The cross-device room session's driver for Windows: see session-drive.ps1 beside it.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0session-drive.ps1" %*
