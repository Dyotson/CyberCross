CyberCross command line tools
=============================

cc-hub  The optional rendezvous and relay server. Run it on a machine with a
        reachable UDP port (default 27077):  cc-hub --listen 0.0.0.0:27077
cc-bot  A headless player for testing sessions without the game. Run
        cc-bot --help for its options.

Pre-release software. See docs/TESTING.md and crates/cc-hub/README.md in the
project repository (https://github.com/Dyotson/CyberCross).

On macOS, binaries downloaded from a browser may be blocked by Gatekeeper:
    xattr -d com.apple.quarantine cc-hub cc-bot

Licence: MIT, see LICENSE. The commit this archive was built from is in VERSION.
