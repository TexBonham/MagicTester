@echo off
title MTG solo simulator
cd /d "%~dp0"
solo-lab.exe serve --dir app --port 5180 --open
if not "%errorlevel%"=="0" pause
