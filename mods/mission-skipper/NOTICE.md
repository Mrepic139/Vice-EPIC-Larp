# Third-party material in Mission Skipper

- `third_party/storylist.h` is ViceHook's list of story missions, unchanged. MIT, Copyright (c) 2026 Ethan Aldrich:
  `third_party/LICENSE-vicehook`. The addon calls ViceHook's `flowRun` by name at run time; no other ViceHook code is
  included.
- The addon is built with Kerosene's addon header, `../gg-extras/third_party/kerosene_addon.h` (MIT, ACDevkit; the addon
  API is by NaVAWU): `../gg-extras/third_party/LICENSE-kerosene`.

The rest is licensed like this repository (GPL-3.0-or-later).
