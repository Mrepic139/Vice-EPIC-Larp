Mods folder
===========

Drop mods here. A mod is a native plugin: a .dll or .asi file. When you
start the game through ViceLarp.exe (with the Mod Menu switch on), every
mod in this folder is loaded.

The launcher reads mods from three places and merges them:
  Larp\mods\                  (this folder)
  Larp\bin\mods\
  %LOCALAPPDATA%\larp\mods\

Managing mods
-------------
Open ViceLarp.exe -> the Mods page -> "Your mods" (in the Classic look:
the Play page -> the "Mods" card):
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

Leonida Menu (you install it yourself)
--------------------------------------
Leonida Menu (github.com/wiktorekdev/leonida-pc) has no licence on its
source, so ViceLarp cannot bring it or build it. To add it:
  1. Get LeonidaLoader_v0.6.elf from AlexZero's Discord.
  2. Download Install-LeonidaPC.exe from the project's GitHub Releases and
     run it next to larp.exe. It puts leonida-v06.dll in this folder and
     its data in leonida-v06\ here.
  3. Play.
Keys: Pause opens it (its own text still says F4: F4 is Kerosene's ghost
key, so ViceLarp moves it for this DLL alone). With Num Lock on, Numpad 7,
1 and 5 stand in for Home, End and F2, which Kerosene and the overlay use.
The Mods page lists it with these steps under Info.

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
