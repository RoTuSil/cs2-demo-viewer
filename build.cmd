@echo off
rem Double-click this: it installs what is missing (after asking), builds the viewer and starts it.
title CS2 Demo Viewer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup.ps1" %*
if errorlevel 1 (
  echo.
  pause
)
