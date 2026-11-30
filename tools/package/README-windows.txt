CyberCross for Windows, and for Linux through Proton
=====================================================

Pre-release software. It has not been confirmed in a running game yet.
Full guide: docs/INSTALL.md in the project repository
(https://github.com/Dyotson/CyberCross).

You need Cyberpunk 2077 patch 2.5 (Steam), RED4ext 1.31 or newer and redscript
0.5.32. Codeware is recommended: without it other players may appear late and
stay behind after they leave. (redscript 1.0.2 cannot compile Codeware 1.21.6.)

Install on Windows
------------------
1. Quit the game.
2. Extract this archive into the game folder (the one that contains "bin" and
   "red4ext"), so that these files end up in
   red4ext\plugins\CyberCross\ . Overwrite when asked.
   Or run red4ext\plugins\CyberCross\install.ps1 from the extracted copy, which
   finds the game, checks the prerequisites and copies the folder:
       powershell -ExecutionPolicy Bypass -File install.ps1
3. Start the game.

Install on Linux (Proton)
-------------------------
Extract the archive anywhere, then run install.sh from the extracted
red4ext/plugins/CyberCross folder:
    bash install.sh
It prints the Steam launch option you must set
(WINEDLLOVERRIDES="winmm=n,b" %command%) and the Visual C++ runtime note.

Uninstall
---------
Delete red4ext/plugins/CyberCross, or run install.ps1 / install.sh with
-Uninstall / --uninstall.

Licence: MIT, see LICENSE. The commit this archive was built from is in VERSION.
