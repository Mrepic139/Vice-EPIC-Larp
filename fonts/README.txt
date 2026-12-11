LarpCity V2 - font library
==========================

These fonts draw V2's own text: the F10 settings menu, the GG Mod and GG
Engine menus, the performance panels and V2's notices, and the examples on
the launcher's Language page. They do not change the game's own text or its
subtitles.

Pick one in F10 (Display > Language > Font) or on the launcher's Language
page. In Arabic the default is Cairo. In other languages the menus keep their
own look unless you pick a font here.

Every family has Arabic and Latin letters and is under the SIL Open Font
License 1.1 (OFL); each one's license is beside it as OFL-<Family>.txt. They
are taken unchanged from Google Fonts (github.com/google/fonts, folder ofl/)
at commit 0971bed9ebd93c249db44ee5a31ec097da47fe24, and each file's SHA-256
is checked when the package is built.

Font                   Designer                                             Style
---------------------  ---------------------------------------------------  ---------------------------
Cairo (default)        Mohamed Gaber, Accademia di Belle Arti di Urbino     modern Kufi, clean
Tajawal                Boutros Fonts, Mourad Boutros, Soulaf Khalifeh       light geometric sans
Almarai                Boutros Fonts, Mourad Boutros                        plain, very readable sans
IBM Plex Sans Arabic   Mike Abbink, Bold Monday, Khajag Apelian, Wael Morcos  technical sans
Noto Sans Arabic       Google                                               neutral sans, wide coverage
Readex Pro             Thomas Jockin, Nadine Chahine, Bonnie Shaver-Troup,  rounded, made for easy reading
                       Santiago Orozco, Héctor Gómez
Alexandria             Mohamed Gaber, Julieta Ulanovsky                     geometric, poster-like
Noto Kufi Arabic       Google                                               Kufi, square and sturdy
Changa                 Eduardo Tunni                                        condensed, sporty
Reem Kufi              Khaled Hosny, Santiago Orozco                        geometric Kufi, display
Noto Naskh Arabic      Google                                               Naskh, book text
Amiri                  Khaled Hosny, Sebastian Kosch                        classical Naskh
El Messiri             Mohamed Gaber, Jovanny Lemonad                       elegant, calligraphic touch
Lalezar                Borna Izadpanah                                      heavy display, bold headlines
Baloo Bhaijaan 2       Ek Type                                              round and friendly

Why Cairo is the default: on a sheet of all fifteen drawn side by side at
menu sizes, Cairo's Arabic stayed clear down to 14 pixels, its modern Kufi
shapes suit a game's menus, and its Latin letters (from Titillium) sit evenly
beside the Arabic in mixed lines such as "F10" or "120 fps". Readex Pro and
Noto Sans Arabic read about as well, but not clearly better.
