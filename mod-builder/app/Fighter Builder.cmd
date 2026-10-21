@echo off
rem The Fighter Builder: starts its local server and opens it in the browser.
cd /d "%~dp0..\.."
python -I mod-builder\app\server.py %*
