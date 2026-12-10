Mods folder
===========

Drop mods here. A mod is a native plugin: a .dll or .asi file. When you
start the game through LarpCity.exe (with the Mod Menu switch on), every
mod in this folder is loaded.

The launcher reads mods from three places and merges them:
  Larp\mods\                  (this folder)
  Larp\bin\mods\
  %LOCALAPPDATA%\larp\mods\

Managing mods
-------------
Open LarpCity.exe -> Play page -> the "Mod Manager" card:
  - Every mod found in the three folders is listed once.
  - The switch beside each one turns it on or off. "Off" just renames the
    file to <name>.off so the loader skips it; flip it back on any time.
  - "Rescan" picks up files you just dropped in. "Open folder" opens this
    folder in Explorer.
  - The master "Mod Menu" switch at the top arms the GG Engine (F11) and
    the mod loader together. Off means neither loads.

Kerosene and GG Extras
----------------------
"Get Kerosene" on the Mods card installs the Kerosene mod menu here
(ViceHook.dll, Kerosene.asi, Kerosene\), checked by SHA-256. In game, F3
opens it. "Add GG Extras" copies extras\GG-Extras.asi here: Kerosene's
Addons > GG Extras page. Kerosene's xinput1_4.dll loader isn't needed:
LarpCity loads ViceHook.dll from this folder itself.

Writing a GG Engine mod
-----------------------
A mod that exports gg_mod_init gets its own switches, sliders, choices,
buttons and read-outs in the GG Engine's Mods tab (F11 in game), kept
across runs. The C header and guide are in the gg-sdk\ folder of this
download (gg_engine.h, gg-engine.md) with an example mod.

Trust
-----
Mods are native code and run with the game's full access to your machine.
Add only ones you trust and, where you can, built or read yourself. The
launcher loads what is here; it does not vet it. LARP_NO_MODS=1 disables
all mod loading regardless of the switch.
