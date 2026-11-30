# Credits

CyberCross is built on, and learned from, other people's open-source work. No code from a
project without a compatible licence is used in this repository.

## Runs on

| Project | Licence | Role |
| --- | --- | --- |
| [RED4ext](https://github.com/wopss/RED4ext) and [RED4ext.SDK](https://github.com/wopss/RED4ext.SDK) by Octavian Dima | MIT | Plugin loader and SDK on Windows. The plugin's entry points and native function registration follow the SDK's examples. |
| [RED4ext-macos](https://github.com/codeman101/RED4ext-macos) and [RED4ext.SDK-macos](https://github.com/codeman101/RED4ext.SDK-macos) | MIT | The same on native macOS. |
| [redscript](https://github.com/jac3km4/redscript) by jekky | MIT | Compiler for the scripts. |
| [Codeware](https://github.com/psiberx/cp2077-codeware) by Pavel Siberx | MIT | Recommended: its dynamic entity system spawns and removes the other players' characters when installed. |

## Techniques

| Source | Licence | What CyberCross took from it |
| --- | --- | --- |
| [Cyberverse](https://github.com/TDUniverse/Cyberverse) by MeFisto94 and TDUniverse, and its fork [choomlink-core](https://github.com/FOX-cOSMIC/choomlink-core) | MIT | How to move a character that the game treats as an NPC (a teleport command through its AI controller, then forcing the AI tick), switching off its collider, and the neutral attitude group that keeps the player's weapons usable around it. Also: putting a weapon in a stand-in character's hand through the transaction system, noticing the local player's shots by wrapping the shoot state, firing a character's weapon the way the game's own AI does, setting a character's health pool, applying a remote player's damage inside the damage pipeline, keeping a flag across the loading screen in the game's global blackboard definitions, and adding menu lines by wrapping the menu's list builder. The code here is written for CyberCross; the approaches are theirs. |
| [RedLib](https://github.com/psiberx/cp2077-red-lib) by Pavel Siberx | MIT | The style of describing native function signatures with templates. |

## Libraries in the core

[snow](https://github.com/mcginty/snow) (Apache-2.0 or MIT) for the Noise handshake, and
the RustCrypto and dalek crates it uses: `chacha20poly1305`, `blake2`, `zeroize`
(Apache-2.0 or MIT), `curve25519-dalek` and `subtle` (BSD-3-Clause).
[arboard](https://github.com/1Password/arboard) (Apache-2.0 or MIT) for the clipboard on
Windows and macOS, with `clipboard-win` (BSL-1.0) and the `objc2` crates (MIT) beneath it.
`Cargo.lock` lists exact versions.

## Thanks

To the people behind NightCoop, Cyberverse, ChoomLink, CyberMP and CyberpunkMP for showing
that Night City works with friends in it, and to everyone porting the modding tools to
macOS.
