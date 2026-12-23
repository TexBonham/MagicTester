@echo off
title MTG solo simulator
cd /d "%~dp0"
if not exist solo-lab.exe (
  echo Unzip the whole folder first, then start this file again.
  pause
  exit /b 1
)
solo-lab.exe serve --dir app --port 5180 --open
if not "%errorlevel%"=="0" pause
