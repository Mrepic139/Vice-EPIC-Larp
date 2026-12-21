LarpCity V2 - font library
==========================

These fonts draw V2's own text: the F10 settings menu, the GG Mod and GG
Engine menus, the performance panels and V2's notices, and the examples on
the launcher's Language page. They do not change the game's own text or its
subtitles.

Pick one in F10 (Display > Language > Font) or on the launcher's Language
page. In Arabic the default is Cairo. In other languages the menus keep their
own look unless you pick a font here.

There are thirty families in four groups: Sans (plain modern letters), Kufi
(square, upright letters), Naskh (the flowing letters of books) and Display
(letters for titles). The game loads only the family in use, so a bigger
library costs nothing while you play.

Every family has Arabic and Latin letters and is under the SIL Open Font
License 1.1 (OFL); each one's license is beside it as OFL-<Family>.txt. They
are taken unchanged from Google Fonts (github.com/google/fonts, folder ofl/)
at commit 0971bed9ebd93c249db44ee5a31ec097da47fe24, and each file's SHA-256
is checked when the package is built.

Font                   Designer                                             Style
---------------------- ---------------------------------------------------- ------------------------------
Sans:
  Cairo (default)      Mohamed Gaber, Accademia di Belle Arti di Urbino     modern sans, clean
  Tajawal              Boutros Fonts, Mourad Boutros, Soulaf Khalifeh       light geometric sans
  Almarai              Boutros Fonts, Mourad Boutros                        sturdy sans, very readable
  IBM Plex Sans Arabic Mike Abbink, Bold Monday, Khajag Apelian, Wael       technical sans
                       Morcos
  Noto Sans Arabic     Google                                               neutral sans, wide coverage
  Readex Pro           Thomas Jockin, Nadine Chahine, Bonnie Shaver-Troup,  wide sans made for reading
                       Santiago Orozco, Héctor Gómez
  Alexandria           Mohamed Gaber, Julieta Ulanovsky                     geometric sans, poster-like
  Vazirmatn            Saber Rastikerdar                                    clear sans for small text
  Mada                 Khaled Hosny, Paul D. Hunt                           clean modern sans
  Zain                 Boutros Fonts                                        contemporary sans
  Beiruti              Boutros Fonts, Arlette Boutros, Volker Schnebel      compact sans
  Harmattan            SIL International                                    plain open sans
Kufi:
  Noto Kufi Arabic     Google                                               kufi, square and sturdy
  Changa               Eduardo Tunni                                        squared kufi, sporty
  Reem Kufi            Khaled Hosny, Santiago Orozco                        geometric kufi display
  Kufam                Original Type, Wael Morcos, Artur Schmal             kufi sans
Naskh:
  Noto Naskh Arabic    Google                                               naskh, book text
  Amiri                Khaled Hosny, Sebastian Kosch                        classical naskh
  Markazi Text         Borna Izadpanah, Florian Runge, Fiona Ross           naskh for long text
  Scheherazade New     SIL International                                    traditional naskh
  Mirza                KB Studio                                            naskh with serifs
Display:
  El Messiri           Mohamed Gaber, Jovanny Lemonad                       elegant, calligraphic touch
  Lalezar              Borna Izadpanah                                      heavy display, bold headlines
  Baloo Bhaijaan 2     Ek Type                                              round and friendly
  Aref Ruqaa           Abdullah Aref, Khaled Hosny, Hermann Zapf            ruqaa calligraphy, titles
  Lemonada             Mohamed Gaber, Eduardo Tunni                         rounded and friendly
  Handjet              Rosetta, David Březina                               pixel game look, titles only
  Rakkas               Zeynep Akay                                          bold display
  Jomhuria             KB Studio                                            heavy condensed headlines
  Badeen Display       Hani Alasadi                                         expressive display

Why Cairo is the default: on a sheet of the first fifteen families drawn
side by side at menu sizes, Cairo's Arabic stayed clear down to 14 pixels,
its modern Kufi shapes suit a game's menus, and its Latin letters (from
Titillium) sit evenly beside the Arabic in mixed lines such as "F10" or
"120 fps". Readex Pro and Noto Sans Arabic read about as well, but not
clearly better.
