CyberCross for macOS (Apple silicon)
====================================

Pre-release software. It has not been confirmed in a running game yet.
Full guide: docs/INSTALL.md in the project repository
(https://github.com/Dyotson/CyberCross).

You need Cyberpunk 2077 2.5.0 (Steam) and the community macOS port of RED4ext
(https://github.com/codeman101/RED4ext-macos), which also needs redscript 0.5.32
(engine/tools/scc). The port ships its own Codeware, which CyberCross uses.

Install
-------
1. Quit the game.
2. Extract this archive into the game folder (the one that contains
   Cyberpunk2077.app and "red4ext"), so that these files end up in
   red4ext/plugins/CyberCross/ . Keep the signatures: use Finder or
   "ditto -x -k <zip> <game folder>", not a tool that rewrites files.
   Or run ./install.sh from the extracted red4ext/plugins/CyberCross folder; it
   finds the game, checks the prerequisites and copies the folder.
3. Start the game with launch_red4ext.sh in the game folder. The Steam Play
   button starts it without mods.

If macOS refuses to open the libraries, clear the quarantine flag:
    xattr -dr com.apple.quarantine "<game folder>/red4ext/plugins/CyberCross"

Uninstall
---------
Delete red4ext/plugins/CyberCross, or run ./install.sh --uninstall.

Licence: MIT, see LICENSE. The commit this archive was built from is in VERSION.
