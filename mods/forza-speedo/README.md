# ForzaSpeedo (tested mod)

> **Held out of V2's builds for now.** Its F7 (km/h or mph) is also V2's first-person key, and it calls
> nine game functions from its own thread with only four of them byte-checked first, a race with the game
> that could crash it. These scripts stay so it can come back once both are solved; CI does not build it
> and the launcher does not list it.

ForzaSpeedo is Suxto's mod: a round speedometer with revs, gear, throttle, brake and handbrake in the bottom-right
corner while you drive. It is licensed GPL-3.0-or-later; its licence ships beside it as
`extras\mods\forza-speedo\LICENSE.txt`. Its author credits the game addresses it reads to ReVIctory
(GPL-3.0-or-later).

- Source: <https://github.com/Suxto/ForzaSpeedoVI>, commit `5dad5f97c553fb5533a54c89924911d86aa3d9a7`. `fetch.sh`
  fetches that commit and stops if the checkout is anything else.
- Built by LarpCity V2's CI from that source, unchanged, with its author's own command (`build.sh`, as its
  `build.cmd`): MinGW-w64 g++, `-O2 -std=c++17 -shared -static`, linked with gdiplus, gdi32 and user32.
- The zip carries it as `extras\mods\forza-speedo.dll`. Copy it into `mods\` (the launcher's mod library does this)
  to turn it on; remove it to turn it off.

## What was checked

- Its whole source (`src/forza_speedo.cpp`, `build.cmd`) was read at that commit. It does not reach the network,
  start programs, touch the registry or write any file. It draws with Windows' GDI+ in a click-through window of its
  own over the game (no Direct3D hooks), with Windows' own Bahnschrift or Segoe UI font; it carries no images, fonts
  or sounds.
- How it works: on its own thread it looks for the game image of build 1.0.2.1 by 16 code bytes, reads the game's
  pause and player state, and calls nine of the game's own getter functions (speed, gear, revs, pedals). Four of them
  are checked byte for byte first; if they differ it shows nothing. It shows only in a vehicle, with the game
  window in front and not paused. Note: those getters are called from the mod's thread, not the game's.
- Loading, checked by reading larp's loader (`apps/larp/src/mods.rs`), not by running: larp loads the `.dll` from
  `mods\` before it maps the game image; the mod looks for the image for up to a minute.
- A MinGW build was made on Linux with the same command. Its exports are only what MinGW exports by itself when a DLL
  names none (GDI+ header classes, libgcc's unwinder), none of the mod's own functions. It imports only gdiplus, gdi32,
  user32 (windows, keys), kernel32 (threads, memory reads) and the C runtime.
- Not played: nobody at LarpCity has driven with it yet.

## Keys

- **F7**: km/h or mph. **Ctrl+F7**: show or hide.
- F7 is also LarpCity's first-person camera key, and the mod's keys are fixed: pressing F7 does both.
